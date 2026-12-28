//! The two filters of a voice: their state, their settings and the fixed flow.

use sounder_modkit::Matrix;

use super::frame::Frame;
use super::params::{
    CUTOFF, DRIVE, ENV_AMOUNT, FILTER_TYPE, FILTER1, FILTER2, KEY_TRACK, PARAM_COUNT, RESONANCE,
};
use super::voice::{VoiceControl, VoiceMore};
use crate::approx;
use crate::filter::kind::{Coefficients, FilterKind, formant_coefficients};
use crate::filter::{Formant, FormantCoefficients, Ladder, LadderCoefficients, StackedSvf};

/// The state of one filter for one side of a voice.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct FilterChannel {
    svf: StackedSvf,
    ladder: Ladder,
    formant: Formant,
    /// The last input, for the interpolation of the oversampling.
    last: f32,
}

/// The phase 106 parts of a voice for one filter step: the state of the
/// voice and its four comb lines.
pub(super) struct More<'a> {
    pub(super) voice: &'a mut VoiceMore,
    pub(super) lines: &'a mut [f32],
}

/// The settings of one filter for one sample.
#[derive(Debug, Clone, Copy)]
pub(super) struct FilterFrame {
    kind: FilterKind,
    pub(super) cutoff: f32,
    pub(super) resonance: f32,
    drive: f32,
    /// The rate of one filter step: the sample rate, or twice it with oversampling.
    pub(super) rate: f32,
    oversample: bool,
    /// The coefficients of the ladder, made once for each control block (the
    /// default for the other kinds).
    ladder: LadderCoefficients,
    /// The coefficients of the formant filter, made like the ones of the ladder.
    formant: FormantCoefficients,
}

impl FilterChannel {
    pub(super) fn reset(&mut self) {
        *self = Self::default();
    }

    /// Filter one sample. The state variable filter must have its coefficients
    /// (see [`filter_pair`]). The types of phase 106 use the state of `more`
    /// for `slot` (the filter times 2 plus the side).
    #[inline]
    pub(super) fn process(
        &mut self,
        input: f32,
        f: &FilterFrame,
        more: &mut More<'_>,
        slot: usize,
    ) -> f32 {
        let input = if f.drive > 0.0 {
            approx::tanh(input * (1.0 + 9.0 * f.drive))
        } else {
            input
        };
        if f.oversample {
            let middle = 0.5 * (self.last + input);
            self.last = input;
            0.5 * (self.step(middle, f, more, slot) + self.step(input, f, more, slot))
        } else {
            self.step(input, f, more, slot)
        }
    }

    #[inline]
    fn step(&mut self, input: f32, f: &FilterFrame, more: &mut More<'_>, slot: usize) -> f32 {
        match f.kind {
            FilterKind::Svf(tap, steep) => self.svf.process(input, tap, steep),
            FilterKind::Ladder => self.ladder.process_with(input, &f.ladder),
            FilterKind::Formant => self.formant.process_with(input, &f.formant),
            _ => self.step_more(input, more, slot),
        }
    }

    /// Filter one sample with a type of phase 106. Not inlined: the older
    /// types keep a small loop.
    #[inline(never)]
    fn step_more(&mut self, input: f32, more: &mut More<'_>, slot: usize) -> f32 {
        let state = &mut more.voice.filters[slot / 2][slot % 2];
        let len = more.lines.len() / 4;
        let line = &mut more.lines[slot * len..(slot + 1) * len];
        state.process(
            input,
            &more.voice.coefficients[slot / 2],
            &mut self.svf,
            &mut self.formant,
            line,
        )
    }
}

impl FilterFrame {
    /// Make the settings of a filter of type `kind` at `cutoff` in Hz with `knobs`.
    #[inline]
    pub(super) fn new(
        kind: FilterKind,
        cutoff: f32,
        knobs: &FilterKnobs,
        frame: &Frame<'_>,
    ) -> Self {
        let (resonance, rate) = (knobs.resonance, frame.filter_rate);
        let ladder = if kind == FilterKind::Ladder {
            LadderCoefficients::new(cutoff, resonance, rate)
        } else {
            LadderCoefficients::default()
        };
        let formant = if kind == FilterKind::Formant {
            formant_coefficients(cutoff, resonance, rate)
        } else {
            FormantCoefficients::default()
        };
        Self {
            kind,
            cutoff,
            resonance,
            drive: knobs.drive,
            rate,
            oversample: frame.oversample,
            ladder,
            formant,
        }
    }

    /// Give the coefficients of a type of phase 106 for the settings of this
    /// frame, the `morph` and the drawn band gains `drawn`.
    #[inline]
    pub(super) fn coefficients(
        &self,
        morph: f32,
        drawn: &[f32; crate::filter::DRAWN_BANDS],
    ) -> Coefficients {
        Coefficients::new(
            self.kind,
            self.cutoff,
            self.resonance,
            morph,
            drawn,
            self.rate,
        )
    }
}

/// Set the coefficients of the state variable filters of both sides of a filter.
#[inline]
pub(super) fn filter_pair(pair: &mut [FilterChannel; 2], f: &FilterFrame) {
    if let FilterKind::Svf(..) | FilterKind::Morph = f.kind {
        let [first, second] = pair;
        first.svf.set_fast(f.cutoff, f.resonance, f.rate);
        second.svf.copy_coefficients(&first.svf);
    }
}

/// The knobs of a filter that a voice reads for each control block.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct FilterKnobs {
    pub(super) cutoff: f32,
    resonance: f32,
    drive: f32,
    pub(super) key_track: f32,
    pub(super) env: f32,
}

impl FilterKnobs {
    /// Read the knobs of the filter with the first parameter `first` from
    /// `value`, which gives the value of a parameter.
    #[inline]
    pub(super) fn new(first: usize, value: impl Fn(usize) -> f32) -> Self {
        Self {
            cutoff: value(first + CUTOFF),
            resonance: value(first + RESONANCE),
            drive: value(first + DRIVE),
            key_track: value(first + KEY_TRACK),
            env: value(first + ENV_AMOUNT),
        }
    }
}

/// The settings of one filter without modulation, for all voices.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct FilterPlan {
    /// The index of the first parameter of the filter.
    pub(super) first: usize,
    /// The type, or `None` for filter 2 when it is off.
    pub(super) kind: Option<FilterKind>,
    pub(super) knobs: FilterKnobs,
    /// Tells if the matrix modulates a setting of the filter: then each voice reads them.
    pub(super) modulated: bool,
}

impl FilterPlan {
    #[inline]
    pub(super) fn new(filter: usize, base: &[f32; PARAM_COUNT], matrix: &Matrix) -> Self {
        let first = if filter == 0 { FILTER1 } else { FILTER2 };
        let step = base[first + FILTER_TYPE] as usize;
        // Filter 2 has "Off" as its first step.
        let step = if filter == 0 {
            Some(step)
        } else {
            step.checked_sub(1)
        };
        Self {
            first,
            kind: step.map(FilterKind::from_step),
            knobs: FilterKnobs::new(first, |index| base[index]),
            modulated: [CUTOFF, RESONANCE, DRIVE, KEY_TRACK, ENV_AMOUNT]
                .iter()
                .any(|offset| matrix.modulates(first + offset)),
        }
    }
}

/// Run the filters of the fixed flow on the frame `out`: filter 2 after
/// filter 1 or next to it (`parallel`). `lines` has the comb lines of the
/// voice, `more` its phase 106 filter state.
#[inline(always)]
pub(super) fn fixed_filters(
    filters: &mut [[FilterChannel; 2]; 2],
    ctl: &VoiceControl,
    parallel: bool,
    mut out: [f32; 2],
    sides: usize,
    lines: &mut [f32],
    more: &mut VoiceMore,
) -> [f32; 2] {
    let [first, second] = &ctl.filters;
    let more = &mut More { voice: more, lines };
    for (side, sample) in out.iter_mut().enumerate().take(sides) {
        let input = *sample;
        let a = first
            .as_ref()
            .map_or(input, |f| filters[0][side].process(input, f, more, side));
        *sample = match (second, parallel) {
            (None, _) => a,
            (Some(f), false) => filters[1][side].process(a, f, more, 2 + side),
            (Some(f), true) => {
                let b = filters[1][side].process(input, f, more, 2 + side);
                a * (1.0 - ctl.balance) + b * ctl.balance
            }
        };
    }
    if sides == 1 {
        out[1] = out[0];
    }
    out
}
