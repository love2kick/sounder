//! The filter of one line of the filter delay.
//!
//! The filter is in a feedback loop, so its loudest frequency must not get louder than 1 in one
//! turn. A band-pass and a notch have the gain 1 there. The peak of a low-pass or a high-pass is
//! `p` times its flat part: the filter takes half of it (in dB) away, and the feedback the other half.

use std::f32::consts::FRAC_1_SQRT_2;

use crate::effects::swap::{Swap, blend};
use crate::filter::{Svf, SvfCoefficients, SvfOutput};

/// The type of a filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(in crate::effects) enum Kind {
    Band,
    Low,
    High,
    Notch,
}

impl Kind {
    /// The names of the types in the order of the steps.
    pub(in crate::effects) const NAMES: &[&str] = &["Band-pass", "Low-pass", "High-pass", "Notch"];

    /// Give the type of a step.
    pub(in crate::effects) fn from_step(step: f32) -> Self {
        match step as usize {
            1 => Self::Low,
            2 => Self::High,
            3 => Self::Notch,
            _ => Self::Band,
        }
    }

    fn is_cut(self) -> bool {
        matches!(self, Self::Low | Self::High)
    }
}

/// The filter of a frequency and a quality, for all types.
#[derive(Debug, Clone, Copy)]
pub(in crate::effects) struct Shape {
    coefficients: SvfCoefficients,
    /// The damping: the band-pass output times it has the gain 1 at its middle.
    damping: f32,
    /// The gain of a low-pass and of a high-pass.
    cut_gain: f32,
}

impl Shape {
    /// Make the filter for a frequency in Hz, a quality and a sample rate in Hz.
    pub(in crate::effects) fn new(hz: f32, quality: f32, rate: f32) -> Self {
        let damping = 1.0 / quality;
        Self {
            coefficients: SvfCoefficients::new(hz, damping, rate),
            damping,
            cut_gain: 1.0 / peak(quality).sqrt(),
        }
    }

    /// Give the output of a type.
    #[inline]
    fn output(&self, kind: Kind, out: SvfOutput) -> f32 {
        match kind {
            Kind::Band => out.band * self.damping,
            Kind::Low => out.low * self.cut_gain,
            Kind::High => out.high * self.cut_gain,
            Kind::Notch => out.low + out.high,
        }
    }

    /// Give the factor of the feedback of a type.
    pub(in crate::effects) fn loop_gain(&self, kind: Kind) -> f32 {
        if kind.is_cut() { self.cut_gain } else { 1.0 }
    }

    /// Give the gain of a type at its loudest frequency.
    pub(in crate::effects) fn loudest(&self, kind: Kind) -> f32 {
        if kind.is_cut() {
            1.0 / self.cut_gain
        } else {
            1.0
        }
    }

    /// Give the gain of a type at a frequency in Hz.
    pub(in crate::effects) fn gain(&self, kind: Kind, hz: f32, rate: f32) -> f32 {
        let [low, band, high] = self.coefficients.powers(hz, rate);
        let gain = match kind {
            Kind::Band => band.sqrt() as f32 * self.damping,
            Kind::Low => low.sqrt() as f32 * self.cut_gain,
            Kind::High => high.sqrt() as f32 * self.cut_gain,
            // The two outputs have opposite signs.
            Kind::Notch => (low.sqrt() - high.sqrt()).abs() as f32,
        };
        gain.max(1e-6)
    }
}

/// Give the peak of a low-pass or a high-pass with 12 dB/octave against its flat part.
fn peak(quality: f32) -> f32 {
    if quality <= FRAC_1_SQRT_2 {
        1.0
    } else {
        quality / (1.0 - 0.25 / (quality * quality)).sqrt()
    }
}

/// A filter that plays. A new type fades in.
#[derive(Debug, Clone)]
pub(in crate::effects) struct LineFilter {
    state: Svf,
    kind: Swap<Kind>,
    pub(in crate::effects) shape: Shape,
    /// The part of the new type in this frame, while a fade runs.
    part: Option<f32>,
}

impl LineFilter {
    pub(in crate::effects) fn new(kind: Kind, shape: Shape, rate: f32) -> Self {
        Self {
            state: Svf::new(),
            kind: Swap::new(kind, rate),
            shape,
            part: None,
        }
    }

    /// Go one frame on with the type `wanted`. Give the factor of the feedback.
    #[inline]
    pub(in crate::effects) fn advance(&mut self, wanted: Kind) -> f32 {
        // A change waits for the end of the fade that runs.
        if wanted != self.kind.now && !self.kind.is_fading() {
            self.kind.go_to(wanted);
        }
        self.part = self.kind.advance();
        self.mixed(|shape, kind| shape.loop_gain(kind))
    }

    /// Filter a sample.
    #[inline]
    pub(in crate::effects) fn process(&mut self, input: f32) -> f32 {
        let out = self.state.process_with(input, &self.shape.coefficients);
        self.mixed(|shape, kind| shape.output(kind, out))
    }

    /// Give the value of the type of now, or the mix of both types in a fade.
    #[inline]
    fn mixed(&self, value: impl Fn(&Shape, Kind) -> f32) -> f32 {
        let now = value(&self.shape, self.kind.now);
        match self.kind.next.zip(self.part) {
            Some((next, part)) => blend(now, value(&self.shape, next), part),
            None => now,
        }
    }

    pub(in crate::effects) fn reset(&mut self) {
        self.state.reset();
    }
}
