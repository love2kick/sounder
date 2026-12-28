//! The filter module.

use sounder_dsp::filter::{
    Diode, DiodeCoefficients, LadderCoefficients, SallenKey, SallenKeyCoefficients, Svf,
    SvfCoefficients, damping,
};
use sounder_dsp::{Ladder, approx};

use super::{Dsp, Io};

/// A filter of one of the types of [`crate::library::FILTER_TYPES`].
pub(super) struct Filter {
    svf: Svf,
    ladder: Ladder,
    diode: Diode,
    sallen: SallenKey,
    rate: f32,
}

/// The frames between two coefficient changes of a filter with an audio-rate cutoff.
const FILTER_STEP: usize = 4;

/// The coefficients of the filter types.
enum Coefficients {
    Svf(SvfCoefficients),
    Ladder(LadderCoefficients),
    Diode(DiodeCoefficients),
    Sallen(SallenKeyCoefficients),
}

impl Filter {
    pub(super) fn new(rate: f32) -> Self {
        Self {
            svf: Svf::new(),
            ladder: Ladder::default(),
            diode: Diode::default(),
            sallen: SallenKey::default(),
            rate,
        }
    }

    /// Make the coefficients of `kind` for a cutoff in Hz and a resonance from 0 to 1.
    fn coefficients(&self, kind: usize, cutoff: f32, resonance: f32) -> Coefficients {
        let cutoff = cutoff.clamp(10.0, self.rate * 0.49);
        match kind {
            4 => Coefficients::Ladder(LadderCoefficients::new(cutoff, resonance, self.rate)),
            5 => Coefficients::Diode(DiodeCoefficients::new(cutoff, resonance, self.rate)),
            6 => Coefficients::Sallen(SallenKeyCoefficients::new(cutoff, resonance, self.rate)),
            _ => Coefficients::Svf(SvfCoefficients::fast(cutoff, damping(resonance), self.rate)),
        }
    }

    /// Filter one sample.
    #[inline]
    fn tick(&mut self, kind: usize, input: f32, c: &Coefficients) -> f32 {
        match c {
            Coefficients::Svf(c) => {
                let out = self.svf.process_with(input, c);
                match kind {
                    1 => out.band,
                    2 => out.high,
                    3 => out.low + out.high,
                    _ => out.low,
                }
            }
            Coefficients::Ladder(c) => self.ladder.process_with(input, c),
            Coefficients::Diode(c) => self.diode.process_with(input, c),
            Coefficients::Sallen(c) => self.sallen.process_with(input, c),
        }
    }
}

impl Dsp for Filter {
    fn process(&mut self, io: &mut Io<'_>) {
        let kind = io.param(0).round().max(0.0) as usize;
        let (cutoff, resonance) = (io.param(1), io.param(2));
        let (input, cutoff_in, resonance_in) = (io.input(0), io.input(1), io.input(2));
        let moving = io.audio_in(1) || io.audio_in(2);
        let at = |i: usize| {
            (
                cutoff * approx::exp2(cutoff_in[i] / 12.0),
                (resonance + resonance_in[i]).clamp(0.0, 1.0),
            )
        };
        let (c, r) = at(0);
        let mut coefficients = self.coefficients(kind, c, r);
        let len = io.len;
        for (i, (out, x)) in io.outs[..len].iter_mut().zip(input).enumerate() {
            // An audio-rate cutoff moves the coefficients each few frames: they need a `tan`.
            if moving && i > 0 && i % FILTER_STEP == 0 {
                let (c, r) = at(i);
                coefficients = self.coefficients(kind, c, r);
            }
            *out = self.tick(kind, *x, &coefficients);
        }
    }
}
