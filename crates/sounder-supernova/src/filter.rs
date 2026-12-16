//! The filter of Supernova: low pass, band pass or high pass, with 12 or 24 dB/octave.
//!
//! The filter is the shared [`sounder_dsp::StackedSvf`]: the 24 dB slope is
//! two state variable filters in series.

use sounder_dsp::SvfTap;

pub use sounder_dsp::StackedSvf as VoiceFilter;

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

    /// The output of the shared filter for this type.
    pub fn tap(self) -> SvfTap {
        match self {
            Self::LowPass => SvfTap::Low,
            Self::BandPass => SvfTap::Band,
            Self::HighPass => SvfTap::High,
        }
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
            let y = filter.process(x, kind.tap(), steep);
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
            let b = filter.process(x, SvfTap::Low, false);
            assert!((a - b).abs() < 1e-5, "{n}: {a} {b}");
        }
    }
}
