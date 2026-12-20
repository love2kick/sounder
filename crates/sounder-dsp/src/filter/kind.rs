//! The filter types of the synths as one set: the type of a step of
//! [`FILTER_TYPES`], the coefficients of a control block and one filter
//! ([`FilterUnit`]) that runs any type.
//!
//! Synth v2 keeps the states of its voices in its own layout and uses
//! [`FilterKind`], [`Coefficients`] and [`MoreFilter`] from here. The synth
//! plugins (Mono, Workstation) use [`FilterUnit`].

use super::{
    Comb, CombCoefficients, DRAWN_BANDS, Diode, DiodeCoefficients, Drawn, DrawnCoefficients,
    Formant, Ladder, LadderCoefficients, Phaser, PhaserCoefficients, SallenKey,
    SallenKeyCoefficients, StackedSvf, SvfTap, comb_line_length, drawn_gains, morph_gains,
};

/// The filter types, in the order of the steps. The types after "Formant"
/// come from phase 106: the steps of older projects stay.
pub const FILTER_TYPES: &[&str] = &[
    "Low 12",
    "Low 24",
    "High 12",
    "High 24",
    "Band 12",
    "Band 24",
    "Notch",
    "Ladder",
    "Formant",
    "SVF morph",
    "Diode",
    "Sallen-Key",
    "Comb +",
    "Comb -",
    "Phaser",
    "Vowel",
    "Drawn",
];

/// The type of a filter.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum FilterKind {
    /// A state variable filter with its output and `true` for 24 dB/octave.
    Svf(SvfTap, bool),
    /// The ladder low pass.
    Ladder,
    /// The formant filter: the cutoff is the vowel.
    Formant,
    /// A state variable filter with a morph of its outputs.
    Morph,
    /// The diode ladder.
    Diode,
    /// The Sallen-Key low pass.
    SallenKey,
    /// A comb filter: `true` for the negative feedback.
    Comb(bool),
    /// The phaser filter.
    Phaser,
    /// A formant filter with the vowel from the morph.
    Vowel,
    /// The filter with a drawn response.
    Drawn,
}

impl FilterKind {
    /// Give the type for a step of [`FILTER_TYPES`]. Other steps give "Low 12".
    pub fn from_step(step: usize) -> Self {
        match step {
            1 => Self::Svf(SvfTap::Low, true),
            2 => Self::Svf(SvfTap::High, false),
            3 => Self::Svf(SvfTap::High, true),
            4 => Self::Svf(SvfTap::Band, false),
            5 => Self::Svf(SvfTap::Band, true),
            6 => Self::Svf(SvfTap::Notch, false),
            7 => Self::Ladder,
            8 => Self::Formant,
            9 => Self::Morph,
            10 => Self::Diode,
            11 => Self::SallenKey,
            12 => Self::Comb(false),
            13 => Self::Comb(true),
            14 => Self::Phaser,
            15 => Self::Vowel,
            16 => Self::Drawn,
            _ => Self::Svf(SvfTap::Low, false),
        }
    }

    /// Tell if the type is one of the older types (state variable, ladder,
    /// formant): they need no [`Coefficients`].
    pub fn is_basic(self) -> bool {
        matches!(self, Self::Svf(..) | Self::Ladder | Self::Formant)
    }
}

/// Give the vowel (0 to 1) of the "Formant" type: the cutoff on its log
/// scale from 20 Hz to 20 kHz.
pub fn formant_vowel(cutoff: f32) -> f32 {
    (cutoff / 20.0).max(1.0).log2() / 1_000.0_f32.log2()
}

/// Give the shift of the formants of the "Vowel" type for a cutoff in Hz.
fn vowel_shift(cutoff: f32) -> f32 {
    (cutoff / 1_000.0).clamp(0.25, 4.0)
}

/// The coefficients of the filter types of phase 106, made once for each control block.
#[derive(Debug, Clone, Copy, Default)]
pub enum Coefficients {
    /// A basic type: no coefficients.
    #[default]
    None,
    /// The gains of the low, band and high outputs.
    Morph([f32; 3]),
    /// The diode ladder.
    Diode(DiodeCoefficients),
    /// The Sallen-Key low pass.
    SallenKey(SallenKeyCoefficients),
    /// The comb filter.
    Comb(CombCoefficients),
    /// The phaser filter.
    Phaser(PhaserCoefficients),
    /// The vowel and the shift of the formants.
    Vowel(f32, f32),
    /// The filter with a drawn response.
    Drawn(DrawnCoefficients),
}

impl Coefficients {
    /// Make the coefficients of `kind` for a `cutoff` in Hz, a `resonance`,
    /// a `morph` (0 to 1), the band gains of a drawn response `drawn` (see
    /// [`drawn_gains`]) and the filter rate in Hz.
    pub fn new(
        kind: FilterKind,
        cutoff: f32,
        resonance: f32,
        morph: f32,
        drawn: &[f32; DRAWN_BANDS],
        rate: f32,
    ) -> Self {
        match kind {
            FilterKind::Svf(..) | FilterKind::Ladder | FilterKind::Formant => Self::None,
            FilterKind::Morph => Self::Morph(morph_gains(morph)),
            FilterKind::Diode => Self::Diode(DiodeCoefficients::new(cutoff, resonance, rate)),
            FilterKind::SallenKey => {
                Self::SallenKey(SallenKeyCoefficients::new(cutoff, resonance, rate))
            }
            FilterKind::Comb(negative) => Self::Comb(CombCoefficients::new(
                cutoff, resonance, negative, morph, rate,
            )),
            FilterKind::Phaser => Self::Phaser(PhaserCoefficients::new(cutoff, resonance, rate)),
            FilterKind::Vowel => Self::Vowel(morph, vowel_shift(cutoff)),
            FilterKind::Drawn => Self::Drawn(DrawnCoefficients::new(cutoff, drawn, rate)),
        }
    }
}

/// The state of the filter types of phase 106 for one side of a filter.
#[derive(Debug, Clone, Copy, Default)]
pub struct MoreFilter {
    diode: Diode,
    sallen_key: SallenKey,
    phaser: Phaser,
    comb: Comb,
    drawn: Drawn,
}

impl MoreFilter {
    /// Filter one sample with a type of phase 106 and its coefficients `c`.
    /// The morph and the vowel types use the state variable filter `svf`
    /// (with its coefficients) and the formant filter `formant`. `line` is
    /// the comb line (see [`comb_line_length`]), `resonance` and `rate` are
    /// the settings of the vowel type.
    #[expect(
        clippy::too_many_arguments,
        reason = "the states of the older types stay with their owner"
    )]
    #[inline]
    pub fn process(
        &mut self,
        input: f32,
        c: &Coefficients,
        svf: &mut StackedSvf,
        formant: &mut Formant,
        line: &mut [f32],
        resonance: f32,
        rate: f32,
    ) -> f32 {
        match c {
            Coefficients::Morph(gains) => svf.process_mix(input, *gains),
            Coefficients::Diode(c) => self.diode.process_with(input, c),
            Coefficients::SallenKey(c) => self.sallen_key.process_with(input, c),
            Coefficients::Comb(c) => self.comb.process_with(input, line, c),
            Coefficients::Phaser(c) => self.phaser.process_with(input, c),
            Coefficients::Vowel(vowel, shift) => {
                formant.process_shifted(input, *vowel, resonance, *shift, rate)
            }
            Coefficients::Drawn(c) => self.drawn.process_with(input, c),
            Coefficients::None => input,
        }
    }
}

/// Give the gain in dB at `hz` of a filter of `kind` with a `cutoff` in Hz,
/// a `resonance`, a `morph` and a drawn response `drawn` (points, empty for
/// [`sounder_core::route::DEFAULT_RESPONSE`]), at the filter `rate`.
pub fn response_db(
    kind: FilterKind,
    hz: f32,
    cutoff: f32,
    resonance: f32,
    morph: f32,
    drawn: &[[f32; 2]],
    rate: f32,
) -> f32 {
    match kind {
        FilterKind::Svf(tap, steep) => {
            StackedSvf::response_db(tap, steep, hz, cutoff, resonance, rate)
        }
        FilterKind::Ladder => Ladder::response_db(hz, cutoff, resonance, rate),
        FilterKind::Formant => Formant::response_db(hz, formant_vowel(cutoff), resonance, rate),
        FilterKind::Morph => {
            StackedSvf::response_mix_db(morph_gains(morph), hz, cutoff, resonance, rate)
        }
        FilterKind::Diode => Diode::response_db(hz, cutoff, resonance, rate),
        FilterKind::SallenKey => SallenKey::response_db(hz, cutoff, resonance, rate),
        FilterKind::Comb(negative) => {
            CombCoefficients::new(cutoff, resonance, negative, morph, rate).response_db(hz, rate)
        }
        FilterKind::Phaser => Phaser::response_db(hz, cutoff, resonance, rate),
        FilterKind::Vowel => {
            Formant::response_db_shifted(hz, morph, resonance, vowel_shift(cutoff), rate)
        }
        FilterKind::Drawn => {
            let points = if drawn.is_empty() {
                &sounder_core::route::DEFAULT_RESPONSE[..]
            } else {
                drawn
            };
            DrawnCoefficients::new(cutoff, &drawn_gains(points), rate).response_db(hz, rate)
        }
    }
}

/// One filter of any type of [`FILTER_TYPES`] for one channel, with its comb
/// line. The "Drawn" type plays the default response
/// ([`sounder_core::route::DEFAULT_RESPONSE`]).
///
/// [`FilterUnit::set`] makes the coefficients once for each control block,
/// [`FilterUnit::process`] filters one sample. Both run in the audio thread.
#[derive(Debug, Clone)]
pub struct FilterUnit {
    kind: FilterKind,
    svf: StackedSvf,
    ladder: Ladder,
    ladder_coefficients: LadderCoefficients,
    formant: Formant,
    more: MoreFilter,
    coefficients: Coefficients,
    /// The comb line ([`comb_line_length`] at the largest rate).
    line: Box<[f32]>,
    cutoff: f32,
    resonance: f32,
    rate: f32,
}

impl FilterUnit {
    /// Make a "Low 12" filter for rates up to `max_rate` in Hz (the comb line
    /// is for this rate). Not in the audio thread: it allocates.
    pub fn new(max_rate: f32) -> Self {
        Self {
            kind: FilterKind::from_step(0),
            svf: StackedSvf::default(),
            ladder: Ladder::default(),
            ladder_coefficients: LadderCoefficients::default(),
            formant: Formant::default(),
            more: MoreFilter::default(),
            coefficients: Coefficients::None,
            line: vec![0.0; comb_line_length(max_rate)].into_boxed_slice(),
            cutoff: 1_000.0,
            resonance: 0.0,
            rate: max_rate,
        }
    }

    /// Set the type, the `cutoff` in Hz, the `resonance` (0 to 1), the
    /// `morph` (0 to 1) and the filter `rate` in Hz for the next samples. A
    /// new type starts from a clear state.
    pub fn set(&mut self, kind: FilterKind, cutoff: f32, resonance: f32, morph: f32, rate: f32) {
        if kind != self.kind {
            self.kind = kind;
            self.reset();
        }
        let cutoff = cutoff.clamp(20.0, 20_000.0);
        (self.cutoff, self.resonance, self.rate) = (cutoff, resonance, rate);
        match kind {
            FilterKind::Svf(..) | FilterKind::Morph => self.svf.set_fast(cutoff, resonance, rate),
            FilterKind::Ladder => {
                self.ladder_coefficients = LadderCoefficients::new(cutoff, resonance, rate);
            }
            _ => {}
        }
        if !kind.is_basic() {
            let drawn = drawn_gains(&sounder_core::route::DEFAULT_RESPONSE);
            self.coefficients = Coefficients::new(kind, cutoff, resonance, morph, &drawn, rate);
        }
    }

    /// Filter one sample.
    #[inline]
    pub fn process(&mut self, input: f32) -> f32 {
        match self.kind {
            FilterKind::Svf(tap, steep) => self.svf.process(input, tap, steep),
            FilterKind::Ladder => self.ladder.process_with(input, &self.ladder_coefficients),
            FilterKind::Formant => {
                let vowel = formant_vowel(self.cutoff);
                self.formant
                    .process(input, vowel, self.resonance, self.rate)
            }
            _ => self.more.process(
                input,
                &self.coefficients,
                &mut self.svf,
                &mut self.formant,
                &mut self.line,
                self.resonance,
                self.rate,
            ),
        }
    }

    /// Clear the state. The type and the coefficients stay.
    pub fn reset(&mut self) {
        self.svf.reset();
        self.ladder = Ladder::default();
        self.formant = Formant::default();
        self.more = MoreFilter::default();
        self.line.fill(0.0);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Give the level in dB of a sine of `hz` through `unit` after it settles.
    fn level_db(unit: &mut FilterUnit, hz: f32, rate: f32) -> f32 {
        let samples = (rate * 0.2) as usize;
        let mut peak = 0.0_f32;
        for n in 0..samples {
            let x = (std::f32::consts::TAU * hz * n as f32 / rate).sin();
            let y = unit.process(x);
            if n > samples / 2 {
                peak = peak.max(y.abs());
            }
        }
        20.0 * peak.max(1e-9).log10()
    }

    #[test]
    fn each_type_filters_like_its_response() {
        let rate = 48_000.0;
        for (step, name) in FILTER_TYPES.iter().enumerate() {
            let kind = FilterKind::from_step(step);
            for hz in [200.0, 3_000.0] {
                let mut unit = FilterUnit::new(rate);
                unit.set(kind, 1_000.0, 0.3, 0.3, rate);
                let measured = level_db(&mut unit, hz, rate);
                let expected = response_db(kind, hz, 1_000.0, 0.3, 0.3, &[], rate);
                // Deep in the stop band only the depth counts.
                let deep = measured < -30.0 && expected < -30.0;
                assert!(
                    deep || (measured - expected).abs() < 3.0,
                    "{name} at {hz} Hz: {measured:.1} dB, expected {expected:.1} dB"
                );
            }
        }
    }

    #[test]
    fn a_new_type_starts_clear_and_the_comb_line_fits_the_rate() {
        let mut unit = FilterUnit::new(96_000.0);
        unit.set(FilterKind::Comb(false), 40.0, 0.9, 0.0, 96_000.0);
        for _ in 0..4_800 {
            unit.process(1.0);
        }
        unit.set(FilterKind::Ladder, 1_000.0, 0.0, 0.0, 96_000.0);
        assert_eq!(unit.process(0.0), 0.0);
    }
}
