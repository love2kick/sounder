//! The values that follow from the parameters: the matrix, the envelopes and the plans.

use sounder_core::level::db_to_gain;
use sounder_modkit::Matrix;

use super::Synth2;
use super::filters::FilterPlan;
use super::frame::Values;
use super::fx::FX_TARGETS;
use super::osc::{Copies, OscPlan};
use super::params::{
    AMP_ENV, ATTACK, DECAY, FILTER_ENV, FILTER_ROUTING, FILTER1, HARD_SYNC, LEVEL, MOD_ENV,
    OSC_PARAMS, OSCILLATORS, PAN, PARAM_COUNT, RELEASE, SUSTAIN, UNISON_BLEND, UNISON_CURVE,
    UNISON_SPREAD, UNISON_VOICES, VOLUME, osc_param,
};
use super::targets::{AUDIO_TARGETS, audio_target, slot_routes};
use crate::envelope::Adsr;
use crate::filter::kind::FilterKind;

/// Tell if `matrix` modulates a time or the sustain of the amp, filter or mod envelope.
fn modulates_envelopes(matrix: &Matrix) -> bool {
    [AMP_ENV, FILTER_ENV, MOD_ENV]
        .iter()
        .any(|first| matrix.modulates_any(*first..*first + RELEASE + 1))
}

impl Synth2 {
    /// Compile the slots of the matrix and the routes of the kit.
    pub(super) fn build_matrix(&mut self) {
        let params = self.params();
        self.matrix.build(
            slot_routes(&params),
            self.kit.routes(),
            PARAM_COUNT,
            audio_target,
        );
        self.envelope_mods = modulates_envelopes(&self.matrix);
        self.fx_modulated = FX_TARGETS.iter().any(|index| self.matrix.modulates(*index));
        if !self.fx_modulated {
            self.chain.clear_mods(&params);
        }
        self.audio_rate = AUDIO_TARGETS
            .iter()
            .any(|index| self.matrix.modulates_audio(*index));
        self.dirty = true;
    }

    /// Set the envelopes of all voices from the parameter targets.
    pub(super) fn update_envelopes(&mut self) {
        let p = self.params();
        for voice in &mut self.voices {
            set_env(&mut voice.state.amp, &p, AMP_ENV);
            set_env(&mut voice.filter_env, &p, FILTER_ENV);
            set_env(&mut voice.mod_env, &p, MOD_ENV);
        }
    }

    /// Read the current values of the ramps and make the values that follow from them.
    pub(super) fn refresh(&mut self) {
        for (index, value) in self.base.iter_mut().enumerate() {
            *value = self.ramps.get(index);
        }
        self.voice_count = self.voice_limit();
        self.refresh_moved(REFRESH_ALL);
        self.dirty = false;
    }

    /// Make the values that follow from the parameters of `parts` (see
    /// [`refresh_parts`]). A ramp calls it for each frame.
    pub(super) fn refresh_moved(&mut self, parts: u8) {
        if parts & REFRESH_VOLUME != 0 {
            self.volume = db_to_gain(self.base[VOLUME]);
        }
        let v = Values {
            base: &self.base,
            spans: &self.spans,
            matrix: &self.matrix,
            mods: &self.scratch.mods,
        };
        let mut new_copies = false;
        for osc in 0..OSCILLATORS {
            if parts & REFRESH_OSC << osc != 0 {
                self.oscs[osc] = OscPlan::new(osc, &self.base, &self.matrix);
            }
            // Modulated copies take the modulation of the last voice: new in each frame of a ramp.
            if parts & REFRESH_COPIES << osc != 0 || self.oscs[osc].own_copies {
                self.copies[osc] = Copies::new(osc, &v);
                new_copies = true;
            }
        }
        if parts & REFRESH_FILTERS != 0 {
            self.filters = std::array::from_fn(|f| FilterPlan::new(f, &self.base, &self.matrix));
            self.comb_filters = self
                .filters
                .iter()
                .any(|plan| matches!(plan.kind, Some(FilterKind::Comb(_))));
        }
        if new_copies {
            self.generation = self.generation.wrapping_add(1);
            let base = &self.base;
            let matrix = &self.matrix;
            let wide = |index: usize| base[index] != 0.0 || matrix.modulates(index);
            self.stereo = (base[UNISON_VOICES] > 0.0 && wide(UNISON_SPREAD))
                || (0..OSCILLATORS).any(|osc| wide(osc_param(osc, PAN)));
        }
    }

    /// Give the modulation of the newest voice to the effect chain once for each control block.
    pub(super) fn modulate_chain(&mut self) {
        if self.fx_countdown > 0 {
            self.fx_countdown -= 1;
            return;
        }
        self.fx_countdown = self.control_frames - 1;
        let mut newest: Option<usize> = None;
        let mut visit = self.live;
        while visit != 0 {
            let index = visit.trailing_zeros() as usize;
            visit &= visit - 1;
            if newest.is_none_or(|n| self.voices[index].age < self.voices[n].age) {
                newest = Some(index);
            }
        }
        if let Some(index) = newest {
            self.chain
                .set_mods(&self.more[index].fx_mods, &self.base, &self.spans);
        }
    }
}

/// The part of [`Synth2::refresh_moved`] with the copies of oscillator 1.
/// The next two bits are the copies of the oscillators 2 and 3.
const REFRESH_COPIES: u8 = 1;

/// The part with the plan of oscillator 1. The next two bits are the oscillators 2 and 3.
const REFRESH_OSC: u8 = 1 << 3;

/// The part with the plans of the filters.
const REFRESH_FILTERS: u8 = 1 << 6;

/// The part with the output gain.
const REFRESH_VOLUME: u8 = 1 << 7;

/// All parts.
const REFRESH_ALL: u8 = u8::MAX;

/// Give the parts of [`Synth2::refresh_moved`] that read parameter `index`.
/// The other parameters have no value that follows from them.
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

/// Set an envelope from the parameters at `base`.
fn set_env(env: &mut Adsr, p: &[f32; PARAM_COUNT], base: usize) {
    env.set(
        p[base + ATTACK],
        p[base + DECAY],
        p[base + SUSTAIN],
        p[base + RELEASE],
    );
}
