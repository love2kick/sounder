//! The settings of the oscillators and the filters without a modulation, for all voices.

use sounder_modkit::Matrix;

use super::filters::FilterPlan;
use super::frame::Values;
use super::fx::FX_TARGETS;
use super::osc::{Copies, OscPlan};
use super::params::{
    AMP_ENV, FILTER_ENV, FILTER_ROUTING, FILTER1, HARD_SYNC, LEVEL, MOD_ENV, OSC_PARAMS,
    OSCILLATORS, PAN, RELEASE, UNISON_BLEND, UNISON_CURVE, UNISON_SPREAD, UNISON_VOICES, VOLUME,
    osc_param,
};
use super::targets::AUDIO_TARGETS;
use crate::filter::kind::FilterKind;

/// The parts of the synth that the matrix modulates.
#[derive(Debug, Clone, Copy, Default)]
pub(super) struct ModUses {
    /// Tells if the matrix modulates an envelope time or sustain.
    pub(super) envelopes: bool,
    /// Tells if a route modulates an audio-rate target.
    pub(super) audio_rate: bool,
    /// Tells if a route modulates a knob of the effect chain: the voices keep its modulation.
    pub(super) effects: bool,
}

impl ModUses {
    /// Find the parts that `matrix` modulates.
    pub(super) fn of(matrix: &Matrix) -> Self {
        Self {
            envelopes: [AMP_ENV, FILTER_ENV, MOD_ENV]
                .iter()
                .any(|first| matrix.modulates_any(*first..*first + RELEASE + 1)),
            audio_rate: AUDIO_TARGETS
                .iter()
                .any(|index| matrix.modulates_audio(*index)),
            effects: FX_TARGETS.iter().any(|index| matrix.modulates(*index)),
        }
    }
}

/// The settings that all voices start from in a control block.
pub(super) struct Plans {
    /// The unison copies of each oscillator without modulation.
    pub(super) copies: [Copies; OSCILLATORS],
    pub(super) oscs: [OscPlan; OSCILLATORS],
    pub(super) filters: [FilterPlan; 2],
    /// The number of changes of the copies: a change tells the voices to make their caches again.
    pub(super) generation: u32,
    /// Tells if a voice can have a different left and right signal.
    pub(super) stereo: bool,
    /// Tells if a filter is a comb filter: a new note clears its lines.
    pub(super) comb_filters: bool,
}

impl Plans {
    /// Make empty plans. [`Plans::refresh`] with all parts fills them.
    pub(super) fn new() -> Self {
        Self {
            copies: [Copies::default(); OSCILLATORS],
            oscs: [OscPlan::default(); OSCILLATORS],
            filters: [FilterPlan::default(); 2],
            generation: 0,
            stereo: true,
            comb_filters: false,
        }
    }

    /// Make the plans that follow from the parameters of `parts` (see
    /// [`refresh_parts`]) with the values of `v`.
    pub(super) fn refresh(&mut self, parts: u8, v: &Values<'_>) {
        let (base, matrix) = (v.base, v.matrix);
        let mut new_copies = false;
        for osc in 0..OSCILLATORS {
            if parts & REFRESH_OSC << osc != 0 {
                self.oscs[osc] = OscPlan::new(osc, base, matrix);
            }
            // Modulated copies take the modulation of the last voice: new in each frame of a ramp.
            if parts & REFRESH_COPIES << osc != 0 || self.oscs[osc].own_copies {
                self.copies[osc] = Copies::new(osc, v);
                new_copies = true;
            }
        }
        if parts & REFRESH_FILTERS != 0 {
            self.filters = std::array::from_fn(|f| FilterPlan::new(f, base, matrix));
            self.comb_filters = self
                .filters
                .iter()
                .any(|plan| matches!(plan.kind, Some(FilterKind::Comb(_))));
        }
        if new_copies {
            self.generation = self.generation.wrapping_add(1);
            let wide = |index: usize| base[index] != 0.0 || matrix.modulates(index);
            self.stereo = (base[UNISON_VOICES] > 0.0 && wide(UNISON_SPREAD))
                || (0..OSCILLATORS).any(|osc| wide(osc_param(osc, PAN)));
        }
    }
}

/// The part of [`Plans::refresh`] with the copies of oscillator 1.
/// The next two bits are the copies of the oscillators 2 and 3.
const REFRESH_COPIES: u8 = 1;

/// The part with the plan of oscillator 1. The next two bits are the oscillators 2 and 3.
const REFRESH_OSC: u8 = 1 << 3;

/// The part with the plans of the filters.
const REFRESH_FILTERS: u8 = 1 << 6;

/// The part with the output gain.
pub(super) const REFRESH_VOLUME: u8 = 1 << 7;

/// All parts.
pub(super) const REFRESH_ALL: u8 = u8::MAX;

/// Give the parts of the values of a synth that read parameter `index`.
/// The other parameters have no value that follows from them.
#[inline]
pub(super) fn refresh_parts(index: usize) -> u8 {
    const ALL_COPIES: u8 = 0b111 * REFRESH_COPIES;
    match index {
        0..HARD_SYNC => {
            let osc = index / OSC_PARAMS;
            match index % OSC_PARAMS {
                LEVEL | PAN => REFRESH_COPIES << osc,
                _ => REFRESH_OSC << osc,
            }
        }
        UNISON_VOICES..=UNISON_BLEND | UNISON_CURVE => ALL_COPIES,
        FILTER1..FILTER_ROUTING => REFRESH_FILTERS,
        VOLUME => REFRESH_VOLUME,
        _ => 0,
    }
}
