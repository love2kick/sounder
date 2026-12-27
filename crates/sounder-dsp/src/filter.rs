//! Voice filters: a state variable filter (topology-preserving transform,
//! after A. Simper / Cytomic), two of them in series for 24 dB/octave, a
//! ladder low-pass and a formant filter. [`more`] has the diode ladder, the
//! Sallen-Key low pass, the phaser, comb and drawn filters. [`kind`] has the
//! filter types of the synths and one filter that runs any type.
//!
//! The filters stay stable when the cutoff changes at each sample, so an
//! envelope can move them without clicks.

use std::f32::consts::PI;

use crate::approx;
use crate::silence::is_silent;

mod blend;
pub mod kind;
pub(crate) mod lanes;
mod more;
pub(crate) use blend::{Gliding, near};
pub use kind::{FILTER_TYPES, FilterKind, FilterUnit};
pub use more::{
    Comb, CombCoefficients, DRAWN_BANDS, DRAWN_RANGE_DB, Diode, DiodeCoefficients, Drawn,
    DrawnCoefficients, MIN_COMB_HZ, Phaser, PhaserCoefficients, SallenKey, SallenKeyCoefficients,
    comb_line_length, drawn_gains,
};
pub(crate) use more::{read_line, write_line};

/// The highest cutoff as a part of the sample rate. A higher cutoff makes the filter unstable.
const MAX_CUTOFF_RATIO: f32 = 0.49;

/// The outputs of a state variable filter for one sample.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct SvfOutput {
    /// The low-pass output.
    pub low: f32,
    /// The band-pass output.
    pub band: f32,
    /// The high-pass output.
    pub high: f32,
}

/// Give the damping `k` (1 / Q) of a resonance from 0 to 1: Q goes from 0.5 to 25.
pub fn damping(resonance: f32) -> f32 {
    let resonance = resonance.clamp(0.0, 1.0);
    1.0 / (0.5 + 24.5 * resonance * resonance)
}

/// A state variable filter with resonance: low-pass, band-pass and high-pass outputs.
#[derive(Debug, Clone, Copy, Default)]
pub struct Svf {
    ic1: f32,
    ic2: f32,
}

impl Svf {
    /// Make a filter with an empty state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Clear the state.
    pub fn reset(&mut self) {
        *self = Self::default();
    }

    /// Tell if the state is silence: too small to change a sample of a sound.
    pub fn is_clear(&self) -> bool {
        is_silent(self.ic1) && is_silent(self.ic2)
    }

    /// Filter one sample. Give the low-pass output.
    ///
    /// `cutoff` is in Hz. `resonance` goes from 0 (no peak) to 1 (a strong peak, close to
    /// self-oscillation).
    pub fn process(&mut self, input: f32, cutoff: f32, resonance: f32, sample_rate: f32) -> f32 {
        self.process_all(input, cutoff, resonance, sample_rate).low
    }

    /// Filter one sample. Give all outputs. The arguments are as for [`Svf::process`].
    pub fn process_all(
        &mut self,
        input: f32,
        cutoff: f32,
        resonance: f32,
        sample_rate: f32,
    ) -> SvfOutput {
        let coefficients = SvfCoefficients::new(cutoff, damping(resonance), sample_rate);
        self.process_with(input, &coefficients)
    }

    /// Filter one sample with coefficients that the caller keeps. Give all outputs.
    ///
    /// A filter with a fixed cutoff uses it: the coefficients need a `tan`.
    pub fn process_with(&mut self, input: f32, c: &SvfCoefficients) -> SvfOutput {
        let v3 = input - self.ic2;
        let v1 = c.a1 * self.ic1 + c.a2 * v3;
        let v2 = self.ic2 + c.a2 * self.ic1 + c.a3 * v3;
        self.ic1 = 2.0 * v1 - self.ic1;
        self.ic2 = 2.0 * v2 - self.ic2;
        SvfOutput {
            low: v2,
            band: v1,
            high: input - c.k * v1 - v2,
        }
    }
}

/// Give the warped cutoff `g` of the filters for a cutoff in Hz: an exact `tan`.
fn warped_cutoff(cutoff: f32, sample_rate: f32) -> f32 {
    let cutoff = cutoff.clamp(10.0, sample_rate * MAX_CUTOFF_RATIO);
    (PI * cutoff / sample_rate).tan()
}

/// The coefficients of a [`Svf`] for one cutoff and one damping.
///
/// The default lets no signal through: set the coefficients before use.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct SvfCoefficients {
    /// The damping (1 / Q).
    pub k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
}

impl SvfCoefficients {
    /// Make the coefficients for a cutoff in Hz, a damping `k` (1 / Q) and a sample rate in Hz.
    ///
    /// `k` = `std::f32::consts::SQRT_2` gives a Butterworth response.
    pub fn new(cutoff: f32, k: f32, sample_rate: f32) -> Self {
        Self::from_g(warped_cutoff(cutoff, sample_rate), k)
    }

    /// Make the coefficients like [`SvfCoefficients::new`] with a fast `tan`
    /// (see [`approx::tan_pi`]): for a cutoff that changes at each sample.
    pub fn fast(cutoff: f32, k: f32, sample_rate: f32) -> Self {
        let cutoff = cutoff.clamp(10.0, sample_rate * MAX_CUTOFF_RATIO);
        Self::from_g(approx::tan_pi(cutoff / sample_rate), k)
    }

    /// Make the coefficients of a stage with the damping `k` and of a stage
    /// without resonance at the same cutoff in Hz: a filter with 24 dB/octave.
    pub(crate) fn pair(cutoff: f32, k: f32, sample_rate: f32) -> [Self; 2] {
        let g = warped_cutoff(cutoff, sample_rate);
        [Self::from_g(g, k), Self::from_g(g, 2.0)]
    }

    /// Give the gains of the low-pass, band-pass and high-pass outputs as power
    /// factors at a frequency in Hz, from the coefficients. A curve on the
    /// window uses it. The band-pass output has the gain 1 / `k` at the cutoff.
    pub fn powers(&self, hz: f32, sample_rate: f32) -> [f64; 3] {
        let hz = f64::from(hz.clamp(0.0, 0.499 * sample_rate));
        let warped = (std::f64::consts::PI * hz / f64::from(sample_rate)).tan();
        let g = f64::from(self.a2) / f64::from(self.a1);
        // The analog filter 1 / (s^2 + k s + 1) at s = j w.
        let w2 = (warped / g).powi(2);
        let k2 = f64::from(self.k).powi(2);
        let whole = (1.0 - w2).powi(2) + k2 * w2;
        [1.0 / whole, w2 / whole, w2 * w2 / whole]
    }

    /// Make the coefficients for the warped cutoff `g` and the damping `k`.
    #[inline]
    fn from_g(g: f32, k: f32) -> Self {
        let a1 = 1.0 / (1.0 + g * (g + k));
        let a2 = g * a1;
        Self {
            k,
            a1,
            a2,
            a3: g * a2,
        }
    }
}

/// The output of a state variable filter that a voice filter uses.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SvfTap {
    /// The low-pass output.
    Low,
    /// The band-pass output.
    Band,
    /// The high-pass output.
    High,
    /// The notch (band reject) output: the low-pass and the high-pass outputs added.
    Notch,
}

impl SvfTap {
    /// Give the output of this tap.
    pub fn pick(self, out: SvfOutput) -> f32 {
        match self {
            Self::Low => out.low,
            Self::Band => out.band,
            Self::High => out.high,
            Self::Notch => out.low + out.high,
        }
    }
}

/// Two state variable filters in series: 12 dB/octave with one stage, 24 dB/octave with both.
///
/// Only the second stage has the resonance, so the peak stays the same for
/// both slopes. The voice sets the cutoff and the resonance with
/// [`StackedSvf::set`] (exact, for a control rate) or [`StackedSvf::set_fast`]
/// (for each sample).
#[derive(Debug, Clone, Copy, Default)]
pub struct StackedSvf {
    first: Svf,
    second: Svf,
    /// The coefficients of the first stage (no resonance).
    plain: SvfCoefficients,
    /// The coefficients of the second stage (with the resonance).
    resonant: SvfCoefficients,
}

impl StackedSvf {
    /// Clear the state. The coefficients stay.
    pub fn reset(&mut self) {
        self.first.reset();
        self.second.reset();
    }

    /// Set the cutoff in Hz and the resonance (0 to 1).
    pub fn set(&mut self, cutoff: f32, resonance: f32, sample_rate: f32) {
        let g = warped_cutoff(cutoff, sample_rate);
        self.plain = SvfCoefficients::from_g(g, 2.0);
        self.resonant = SvfCoefficients::from_g(g, damping(resonance));
    }

    /// Set the cutoff and the resonance like [`StackedSvf::set`] with a fast `tan`.
    pub fn set_fast(&mut self, cutoff: f32, resonance: f32, sample_rate: f32) {
        let cutoff = cutoff.clamp(10.0, sample_rate * MAX_CUTOFF_RATIO);
        let g = approx::tan_pi(cutoff / sample_rate);
        self.plain = SvfCoefficients::from_g(g, 2.0);
        self.resonant = SvfCoefficients::from_g(g, damping(resonance));
    }

    /// Take the coefficients of `other`: for the second side of a stereo filter.
    pub fn copy_coefficients(&mut self, other: &Self) {
        self.plain = other.plain;
        self.resonant = other.resonant;
    }

    /// Filter one sample. `steep` selects 24 dB/octave (else 12 dB/octave).
    pub fn process(&mut self, input: f32, tap: SvfTap, steep: bool) -> f32 {
        let input = if steep {
            tap.pick(self.first.process_with(input, &self.plain))
        } else {
            input
        };
        tap.pick(self.second.process_with(input, &self.resonant))
    }

    /// Filter one sample with the resonant stage only (12 dB/octave) and
    /// give the mix of its outputs with the gains `[low, band, high]`.
    pub fn process_mix(&mut self, input: f32, gains: [f32; 3]) -> f32 {
        let out = self.second.process_with(input, &self.resonant);
        gains[0] * out.low + gains[1] * out.band + gains[2] * out.high
    }
}

/// Give the gains `[low, band, high]` of the morph of a state variable
/// filter from 0 to 1: low pass, band pass, high pass, then notch (the low
/// pass comes back next to the high pass).
pub fn morph_gains(morph: f32) -> [f32; 3] {
    let position = morph.clamp(0.0, 1.0) * 3.0;
    let t = position.fract();
    match position as usize {
        0 => [1.0 - t, t, 0.0],
        1 => [0.0, 1.0 - t, t],
        2 => [t, 0.0, 1.0],
        _ => [1.0, 0.0, 1.0],
    }
}

/// The highest resonance feedback of the ladder: a little above the limit of self-oscillation (4).
const LADDER_MAX_FEEDBACK: f32 = 4.2;

/// A four-pole (24 dB/octave) ladder low-pass with a soft clip in the feedback.
///
/// Four one-pole stages in the zero-delay-feedback form (after V. Zavalishin,
/// "The Art of VA Filter Design"). The feedback is solved without a delay,
/// then [`approx::tanh`] limits the input of the first stage: a high
/// resonance makes a stable, round self-oscillation.
#[derive(Debug, Clone, Copy, Default)]
pub struct Ladder {
    stages: [f32; 4],
}

impl Ladder {
    /// Clear the state.
    pub fn reset(&mut self) {
        self.stages = [0.0; 4];
    }

    /// Filter one sample. `cutoff` is in Hz, `resonance` goes from 0 to 1
    /// (self-oscillation from about 0.95).
    pub fn process(&mut self, input: f32, cutoff: f32, resonance: f32, sample_rate: f32) -> f32 {
        self.process_with(
            input,
            &LadderCoefficients::new(cutoff, resonance, sample_rate),
        )
    }

    /// Filter one sample with coefficients that [`LadderCoefficients::new`]
    /// made. A voice makes them once for each control block.
    pub fn process_with(&mut self, input: f32, c: &LadderCoefficients) -> f32 {
        // The output of the last stage is `G^4 u + s`, with `s` from the states.
        let mut s = 0.0;
        for state in self.stages {
            s = s * c.big_g + state * c.state_gain;
        }
        // The resonance takes away the bass: a part of the feedback gain comes back.
        let u = approx::tanh((input * c.input_gain - c.k * s) * c.solve);
        let mut x = u;
        for state in &mut self.stages {
            let v = (x - *state) * c.big_g;
            let y = v + *state;
            *state = flush(y + v);
            x = y;
        }
        x
    }
}

/// The coefficients of a [`Ladder`] for one cutoff and one resonance.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct LadderCoefficients {
    big_g: f32,
    /// The reciprocal of `1 + g`.
    state_gain: f32,
    k: f32,
    input_gain: f32,
    /// The reciprocal of `1 + k G^4`.
    solve: f32,
}

impl LadderCoefficients {
    /// Make the coefficients for a `cutoff` in Hz and a `resonance` from 0 to 1.
    pub fn new(cutoff: f32, resonance: f32, sample_rate: f32) -> Self {
        let cutoff = cutoff.clamp(10.0, sample_rate * MAX_CUTOFF_RATIO);
        let g = approx::tan_pi(cutoff / sample_rate);
        let big_g = g / (1.0 + g);
        let k = resonance.clamp(0.0, 1.0) * LADDER_MAX_FEEDBACK;
        let g4 = big_g * big_g * big_g * big_g;
        Self {
            big_g,
            state_gain: 1.0 / (1.0 + g),
            k,
            input_gain: 1.0 + 0.5 * k,
            solve: 1.0 / (1.0 + k * g4),
        }
    }
}

/// The number of formants of the formant filter.
const FORMANTS: usize = 3;

/// The formant frequencies (Hz) and levels of the vowels A, E, I, O, U.
const VOWELS: [[(f32, f32); FORMANTS]; 5] = [
    [(800.0, 1.0), (1_150.0, 0.5), (2_900.0, 0.25)],
    [(400.0, 1.0), (1_600.0, 0.35), (2_700.0, 0.2)],
    [(300.0, 1.0), (2_200.0, 0.3), (3_000.0, 0.2)],
    [(450.0, 1.0), (800.0, 0.6), (2_830.0, 0.1)],
    [(325.0, 1.0), (700.0, 0.3), (2_530.0, 0.05)],
];

/// A formant filter: three band-pass filters at the formants of a vowel.
///
/// The position from 0 to 1 moves through the vowels A, E, I, O and U.
#[derive(Debug, Clone, Copy, Default)]
pub struct Formant {
    bands: [Svf; FORMANTS],
}

impl Formant {
    /// Clear the state.
    pub fn reset(&mut self) {
        self.bands = [Svf::new(); FORMANTS];
    }

    /// Tell if the state is silence (see [`Svf::is_clear`]).
    pub(crate) fn is_clear(&self) -> bool {
        self.bands.iter().all(Svf::is_clear)
    }

    /// Filter one sample with the coefficients `c`. A voice makes them once
    /// for each control block.
    pub fn process_with(&mut self, input: f32, c: &FormantCoefficients) -> f32 {
        let mut out = 0.0;
        for ((band, coefficients), level) in self.bands.iter_mut().zip(&c.bands).zip(c.levels) {
            // The band-pass output has the gain `1 / k` at its center: the scale makes it 1.
            out += band.process_with(input, coefficients).band * c.k * level;
        }
        flush(out * 4.0)
    }
}

/// The coefficients of a [`Formant`] for one vowel, one resonance and one shift.
#[derive(Debug, Clone, Copy, Default, PartialEq)]
pub struct FormantCoefficients {
    bands: [SvfCoefficients; FORMANTS],
    /// The level of each formant.
    levels: [f32; FORMANTS],
    /// The damping of all bands.
    k: f32,
}

impl FormantCoefficients {
    /// Make the coefficients. `vowel` goes from 0 (A) to 1 (U), `resonance`
    /// from 0 to 1. The formant frequencies get the factor `shift` (1: the
    /// vowels as they are).
    pub fn new(vowel: f32, resonance: f32, shift: f32, sample_rate: f32) -> Self {
        let position = vowel.clamp(0.0, 1.0) * (VOWELS.len() - 1) as f32;
        let index = (position as usize).min(VOWELS.len() - 2);
        let t = position - index as f32;
        // Q from 4 to 20.
        let k = 1.0 / (4.0 + 16.0 * resonance.clamp(0.0, 1.0));
        let formants = VOWELS[index].iter().zip(&VOWELS[index + 1]);
        let mut c = Self {
            k,
            ..Self::default()
        };
        for ((band, level), (a, b)) in c.bands.iter_mut().zip(&mut c.levels).zip(formants) {
            let frequency = (a.0 + (b.0 - a.0) * t) * shift;
            *band = SvfCoefficients::fast(frequency, k, sample_rate);
            *level = a.1 + (b.1 - a.1) * t;
        }
        c
    }
}

/// A complex number for the response curves: real and imaginary part.
pub(crate) type Complex = (f64, f64);

fn mul(a: Complex, b: Complex) -> Complex {
    (a.0 * b.0 - a.1 * b.1, a.0 * b.1 + a.1 * b.0)
}

fn div(a: Complex, b: Complex) -> Complex {
    let den = b.0 * b.0 + b.1 * b.1;
    ((a.0 * b.0 + a.1 * b.1) / den, (a.1 * b.0 - a.0 * b.1) / den)
}

/// Give the analog frequency `w` of `hz` for a filter at `cutoff`: the filters
/// are bilinear transforms with a prewarped cutoff, so the analog response at
/// this `w` is exact.
fn warped(hz: f32, cutoff: f32, rate: f32) -> f64 {
    let cutoff = f64::from(cutoff.clamp(10.0, rate * MAX_CUTOFF_RATIO));
    let rate = f64::from(rate);
    (std::f64::consts::PI * f64::from(hz).min(rate * 0.499) / rate).tan()
        / (std::f64::consts::PI * cutoff / rate).tan()
}

/// Give the complex response of one state variable filter tap with the damping `k` at `w`.
fn svf_response(tap: SvfTap, w: f64, k: f64) -> Complex {
    // H(jw) = N / (1 - w^2 + j k w). The numerators: low 1, band j w, high -w^2, notch 1 - w^2.
    let numerator = match tap {
        SvfTap::Low => (1.0, 0.0),
        SvfTap::Band => (0.0, w),
        SvfTap::High => (-w * w, 0.0),
        SvfTap::Notch => (1.0 - w * w, 0.0),
    };
    div(numerator, (1.0 - w * w, k * w))
}

/// Give the level of a complex response in dB.
fn level_db(h: Complex) -> f32 {
    (10.0 * (h.0 * h.0 + h.1 * h.1).max(1e-12).log10()) as f32
}

impl StackedSvf {
    /// Give the gain in dB at `hz` of the filter with `tap`, `steep`, `cutoff`
    /// in Hz and `resonance` (0 to 1). The user interface draws the curve with it.
    pub fn response_db(
        tap: SvfTap,
        steep: bool,
        hz: f32,
        cutoff: f32,
        resonance: f32,
        rate: f32,
    ) -> f32 {
        level_db(Self::response(tap, steep, hz, cutoff, resonance, rate))
    }

    /// Give the complex response at `hz`. The arguments are as for [`Self::response_db`].
    pub(crate) fn response(
        tap: SvfTap,
        steep: bool,
        hz: f32,
        cutoff: f32,
        resonance: f32,
        rate: f32,
    ) -> Complex {
        let w = warped(hz, cutoff, rate);
        let h = svf_response(tap, w, f64::from(damping(resonance)));
        if steep {
            mul(h, svf_response(tap, w, 2.0))
        } else {
            h
        }
    }
}

impl StackedSvf {
    /// Give the gain in dB at `hz` of the resonant stage with the output
    /// gains `gains` (see [`morph_gains`]).
    pub fn response_mix_db(
        gains: [f32; 3],
        hz: f32,
        cutoff: f32,
        resonance: f32,
        rate: f32,
    ) -> f32 {
        let w = warped(hz, cutoff, rate);
        let k = f64::from(damping(resonance));
        let mut sum = (0.0, 0.0);
        for (tap, gain) in [SvfTap::Low, SvfTap::Band, SvfTap::High]
            .into_iter()
            .zip(gains)
        {
            let h = svf_response(tap, w, k);
            sum = (sum.0 + h.0 * f64::from(gain), sum.1 + h.1 * f64::from(gain));
        }
        level_db(sum)
    }
}

impl Ladder {
    /// Give the gain in dB at `hz` of the ladder with `cutoff` in Hz and
    /// `resonance` (0 to 1), without the soft clip.
    pub fn response_db(hz: f32, cutoff: f32, resonance: f32, rate: f32) -> f32 {
        let w = warped(hz, cutoff, rate);
        let k = f64::from(resonance.clamp(0.0, 1.0) * LADDER_MAX_FEEDBACK);
        let pole = (1.0, w);
        let four = mul(mul(pole, pole), mul(pole, pole));
        level_db(div((1.0 + 0.5 * k, 0.0), (four.0 + k, four.1)))
    }
}

impl Formant {
    /// Give the gain in dB at `hz` of the formant filter at `vowel` (0 to 1)
    /// with `resonance` (0 to 1).
    pub fn response_db(hz: f32, vowel: f32, resonance: f32, rate: f32) -> f32 {
        Self::response_db_shifted(hz, vowel, resonance, 1.0, rate)
    }

    /// Give the gain in dB like [`Formant::response_db`] with the formant
    /// frequencies times `shift`.
    pub fn response_db_shifted(hz: f32, vowel: f32, resonance: f32, shift: f32, rate: f32) -> f32 {
        level_db(Self::response(hz, vowel, resonance, shift, rate))
    }

    /// Give the complex response at `hz`. The arguments are as for
    /// [`Formant::response_db_shifted`].
    pub(crate) fn response(hz: f32, vowel: f32, resonance: f32, shift: f32, rate: f32) -> Complex {
        let position = vowel.clamp(0.0, 1.0) * (VOWELS.len() - 1) as f32;
        let index = (position as usize).min(VOWELS.len() - 2);
        let t = position - index as f32;
        let k = 1.0 / (4.0 + 16.0 * resonance.clamp(0.0, 1.0));
        let mut sum = (0.0, 0.0);
        for (a, b) in VOWELS[index].iter().zip(&VOWELS[index + 1]) {
            let frequency = (a.0 + (b.0 - a.0) * t) * shift;
            let level = f64::from((a.1 + (b.1 - a.1) * t) * k * 4.0);
            let h = svf_response(SvfTap::Band, warped(hz, frequency, rate), f64::from(k));
            sum = (sum.0 + h.0 * level, sum.1 + h.1 * level);
        }
        sum
    }
}

/// Give 0 for a value that is so small that it would become subnormal.
fn flush(value: f32) -> f32 {
    if value.abs() < 1e-20 { 0.0 } else { value }
}

#[cfg(test)]
mod tests {
    use super::*;

    const RATE: f32 = 48_000.0;

    /// Give the output amplitude of a sine at `hz` after the filter settles.
    fn gain_at(hz: f32, cutoff: f32, resonance: f32) -> f32 {
        let mut filter = Svf::new();
        let mut peak = 0.0_f32;
        for n in 0..48_000 {
            let input = (2.0 * PI * hz * n as f32 / RATE).sin();
            let output = filter.process(input, cutoff, resonance, RATE);
            if n > 24_000 {
                peak = peak.max(output.abs());
            }
        }
        peak
    }

    /// Give the high-pass output amplitude of a sine at `hz` after the filter settles.
    fn high_gain_at(hz: f32, cutoff: f32) -> f32 {
        let mut filter = Svf::new();
        let mut peak = 0.0_f32;
        for n in 0..48_000 {
            let input = (2.0 * PI * hz * n as f32 / RATE).sin();
            let output = filter.process_all(input, cutoff, 0.0, RATE).high;
            if n > 24_000 {
                peak = peak.max(output.abs());
            }
        }
        peak
    }

    #[test]
    fn high_pass_cuts_low_frequencies() {
        assert!(high_gain_at(50.0, 2_000.0) < 0.05);
        assert!((high_gain_at(10_000.0, 500.0) - 1.0).abs() < 0.05);
    }

    #[test]
    fn passes_low_and_cuts_high_frequencies() {
        assert!((gain_at(100.0, 2_000.0, 0.0) - 1.0).abs() < 0.05);
        assert!(gain_at(10_000.0, 1_000.0, 0.0) < 0.05);
    }

    #[test]
    fn resonance_makes_a_peak_at_cutoff() {
        assert!(gain_at(1_000.0, 1_000.0, 0.8) > 3.0);
        assert!(gain_at(1_000.0, 1_000.0, 0.0) < 0.6);
    }

    #[test]
    fn stays_finite_with_extreme_cutoff() {
        let mut filter = Svf::new();
        for n in 0..10_000 {
            let cutoff = if n % 2 == 0 { 1.0e6 } else { 0.0 };
            let output = filter.process(1.0, cutoff, 1.0, RATE);
            assert!(output.is_finite());
        }
    }

    /// Give the output amplitude of a sine at `hz` through `filter` after it settles.
    fn response(hz: f32, mut filter: impl FnMut(f32) -> f32) -> f32 {
        let mut peak = 0.0_f32;
        for n in 0..48_000 {
            let output = filter((2.0 * PI * hz * n as f32 / RATE).sin() * 0.1);
            if n > 24_000 {
                peak = peak.max(output.abs());
            }
        }
        peak / 0.1
    }

    #[test]
    fn stacked_filter_has_12_and_24_db_slopes() {
        let gain = |hz: f32, steep: bool| {
            let mut filter = StackedSvf::default();
            filter.set(1_000.0, 0.0, RATE);
            response(hz, |x| filter.process(x, SvfTap::Low, steep))
        };
        // Two octaves above the cutoff: about -24 dB and -48 dB.
        assert!(gain(100.0, true) > 0.9);
        assert!((0.03..0.1).contains(&gain(4_000.0, false)));
        assert!(gain(4_000.0, true) < 0.01);
        let mut fast = StackedSvf::default();
        let mut exact = StackedSvf::default();
        fast.set_fast(2_000.0, 0.5, RATE);
        exact.set(2_000.0, 0.5, RATE);
        for n in 0..1_000 {
            let x = ((n % 41) as f32 / 20.0) - 1.0;
            let (a, b) = (
                fast.process(x, SvfTap::Notch, true),
                exact.process(x, SvfTap::Notch, true),
            );
            assert!((a - b).abs() < 0.01, "{n}: {a} {b}");
        }
    }

    #[test]
    fn ladder_cuts_24_db_and_oscillates_with_bounds() {
        let gain = |hz: f32| {
            let mut ladder = Ladder::default();
            response(hz, |x| ladder.process(x, 1_000.0, 0.0, RATE))
        };
        assert!(gain(100.0) > 0.8, "{}", gain(100.0));
        assert!(gain(4_000.0) < 0.01, "{}", gain(4_000.0));
        // Full resonance: a tone at the cutoff after one click, never louder than about 1.
        let mut ladder = Ladder::default();
        let out: Vec<f32> = (0..48_000)
            .map(|n| ladder.process(if n == 0 { 1.0 } else { 0.0 }, 1_000.0, 1.0, RATE))
            .collect();
        let late = out[40_000..].iter().fold(0.0_f32, |m, s| m.max(s.abs()));
        assert!(late > 0.05 && late < 1.5, "{late}");
        assert!(out.iter().all(|s| s.is_finite()));
    }

    #[test]
    fn formant_passes_the_formants_of_the_vowel() {
        let shifted = |hz: f32, vowel: f32, shift: f32| {
            let mut formant = Formant::default();
            let c = FormantCoefficients::new(vowel, 0.5, shift, RATE);
            response(hz, |x| formant.process_with(x, &c))
        };
        let gain = |hz: f32, vowel: f32| shifted(hz, vowel, 1.0);
        // A: the first formant at 800 Hz. I: at 300 Hz.
        assert!(gain(800.0, 0.0) > 4.0 * gain(300.0, 0.0));
        assert!(gain(300.0, 0.5) > 4.0 * gain(800.0, 0.5));
        // The shift moves the formants of A one octave up.
        assert!(shifted(1_600.0, 0.0, 2.0) > 4.0 * shifted(600.0, 0.0, 2.0));
    }

    #[test]
    fn ladder_with_coefficients_gives_the_samples_of_process() {
        let mut a = Ladder::default();
        let mut b = Ladder::default();
        let c = LadderCoefficients::new(900.0, 0.6, RATE);
        for n in 0..4_800 {
            let x = (2.0 * PI * 110.0 * n as f32 / RATE).sin();
            assert_eq!(a.process(x, 900.0, 0.6, RATE), b.process_with(x, &c));
        }
    }
}
