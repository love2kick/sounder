//! The filter of Supernova: low pass, band pass or high pass, with 12 or 24 dB/octave.
//!
//! The 24 dB slope is two state variable filters in series. Only the second
//! one has the resonance, so the peak stays the same for both slopes.
//!
//! The test `matches_the_shared_filter` checks that a stage gives the same
//! output as [`sounder_dsp::Svf`].

use sounder_dsp::SvfOutput;

/// The filter type.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterType {
    /// Low pass.
    LowPass,
    /// Band pass.
    BandPass,
    /// High pass.
    HighPass,
}

impl FilterType {
    /// All types, in the order of the parameter steps.
    pub const ALL: [Self; 3] = [Self::LowPass, Self::BandPass, Self::HighPass];

    /// The names for a stepped parameter.
    pub const NAMES: [&str; 3] = ["Low pass", "Band pass", "High pass"];

    /// Give the type for a parameter step. A step out of range gives the low pass.
    pub fn from_step(step: f32) -> Self {
        Self::ALL
            .get(step.max(0.0).round() as usize)
            .copied()
            .unwrap_or(Self::LowPass)
    }

    fn pick(self, out: SvfOutput) -> f32 {
        match self {
            Self::LowPass => out.low,
            Self::BandPass => out.band,
            Self::HighPass => out.high,
        }
    }
}

/// The highest cutoff as a part of the sample rate. A higher cutoff makes the filter unstable.
const MAX_CUTOFF_RATIO: f32 = 0.49;

/// The coefficients of one state variable filter stage (topology-preserving transform).
#[derive(Debug, Clone, Copy, Default)]
struct Coefficients {
    k: f32,
    a1: f32,
    a2: f32,
    a3: f32,
}

impl Coefficients {
    /// Calculate the coefficients for `g` (the warped cutoff) and the damping `k` (1 / Q).
    fn new(g: f32, k: f32) -> Self {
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

/// The state of one filter stage.
#[derive(Debug, Clone, Copy, Default)]
struct Stage {
    ic1: f32,
    ic2: f32,
}

impl Stage {
    fn process(&mut self, input: f32, c: &Coefficients) -> SvfOutput {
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

/// The filter of one voice.
///
/// The voice sets the cutoff and the resonance at a control rate
/// ([`VoiceFilter::set`]): the calculation needs a `tan`. The stages are the
/// same as [`sounder_dsp::Svf`].
#[derive(Debug, Clone, Copy, Default)]
pub struct VoiceFilter {
    first: Stage,
    second: Stage,
    /// The coefficients of the first stage (no resonance).
    plain: Coefficients,
    /// The coefficients of the second stage (with the resonance).
    resonant: Coefficients,
}

impl VoiceFilter {
    /// Clear the state. The coefficients stay.
    pub fn reset(&mut self) {
        self.first = Stage::default();
        self.second = Stage::default();
    }

    /// Set the cutoff in Hz and the resonance (0 to 1).
    pub fn set(&mut self, cutoff: f32, resonance: f32, sample_rate: f32) {
        let cutoff = cutoff.clamp(10.0, sample_rate * MAX_CUTOFF_RATIO);
        let g = (std::f32::consts::PI * cutoff / sample_rate).tan();
        let r = resonance.clamp(0.0, 1.0);
        // Q from 0.5 (resonance 0) to 25 (resonance 1), as in `sounder_dsp::Svf`.
        self.plain = Coefficients::new(g, 2.0);
        self.resonant = Coefficients::new(g, 1.0 / (0.5 + 24.5 * r * r));
    }

    /// Filter one sample. `steep` selects 24 dB/octave (else 12 dB/octave).
    pub fn process(&mut self, input: f32, kind: FilterType, steep: bool) -> f32 {
        let input = if steep {
            kind.pick(self.first.process(input, &self.plain))
        } else {
            input
        };
        kind.pick(self.second.process(input, &self.resonant))
    }
}

#[cfg(test)]
mod tests {
    use std::f32::consts::TAU;

    use super::*;

    const RATE: f32 = 48_000.0;

    /// Give the output level of a sine at `frequency` after the filter.
    fn gain(kind: FilterType, steep: bool, frequency: f32) -> f32 {
        let mut filter = VoiceFilter::default();
        let mut peak: f32 = 0.0;
        for n in 0..24_000 {
            let x = (TAU * frequency * n as f32 / RATE).sin();
            if n == 0 {
                filter.set(1_000.0, 0.0, RATE);
            }
            let y = filter.process(x, kind, steep);
            if n > 12_000 {
                peak = peak.max(y.abs());
            }
        }
        peak
    }

    #[test]
    fn slopes_and_types() {
        // Two octaves above the cutoff: about -24 dB (12 dB) and -48 dB (24 dB).
        let soft = gain(FilterType::LowPass, false, 4_000.0);
        let steep = gain(FilterType::LowPass, true, 4_000.0);
        assert!(soft < 0.1 && soft > 0.03, "{soft}");
        assert!(steep < 0.01, "{steep}");
        assert!(gain(FilterType::HighPass, true, 250.0) < 0.01);
        assert!(gain(FilterType::HighPass, true, 8_000.0) > 0.9);
        // Without resonance the band pass has a gain of 0.5 at the cutoff.
        assert!(gain(FilterType::BandPass, false, 1_000.0) > 0.45);
        assert!(gain(FilterType::BandPass, true, 8_000.0) < 0.05);
    }

    #[test]
    fn matches_the_shared_filter() {
        let mut shared = sounder_dsp::Svf::new();
        let mut filter = VoiceFilter::default();
        filter.set(700.0, 0.6, RATE);
        for n in 0..1_000 {
            let x = ((n % 37) as f32 / 18.0) - 1.0;
            let a = shared.process(x, 700.0, 0.6, RATE);
            let b = filter.process(x, FilterType::LowPass, false);
            assert!((a - b).abs() < 1e-5, "{n}: {a} {b}");
        }
    }
}
