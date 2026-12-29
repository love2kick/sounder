//! The values of the synth that follow from the parameters: the matrix, the
//! envelopes, the volume and the plans.

use sounder_core::level::db_to_gain;

use super::Synth2;
use super::frame::Values;
use super::fx;
use super::params::{
    AMP_ENV, ATTACK, BEND_RANGE, DECAY, ENV_PARAMS, FILTER_ENV, FX_SLOT1, MATRIX, MOD_ENV,
    PARAM_COUNT, RELEASE, SLOT_ON1, SUSTAIN, VOICE_MODE, VOLUME,
};
use super::plans::{ModUses, REFRESH_ALL, REFRESH_VOLUME};
use super::targets::{audio_target, slot_routes};
use crate::envelope::Adsr;
use crate::instrument::Instrument;

/// What a new parameter value makes again for all voices.
#[derive(Debug, Clone, Copy, Default)]
struct Rebuild {
    envelopes: bool,
    matrix: bool,
}

impl Synth2 {
    /// Set the values of `params`, parameter index and value, and make what follows from them
    /// one time. An index out of range changes nothing.
    pub(super) fn set_targets(&mut self, params: impl Iterator<Item = (usize, f32)> + Clone) {
        let mut parts = Rebuild::default();
        for (index, value) in params.clone() {
            self.set_target(index, value, &mut parts);
        }
        if parts.envelopes {
            self.update_envelopes();
        }
        if parts.matrix {
            self.build_matrix();
        }
        let mut targets = None;
        for (index, _) in params.filter(|(index, _)| fx::is_chain_param(*index)) {
            let targets = targets.get_or_insert_with(|| self.params());
            self.chain.set(index, targets[index], targets);
        }
    }

    /// Set the target of parameter `index` and add to `parts` what follows from it.
    fn set_target(&mut self, index: usize, value: f32, parts: &mut Rebuild) {
        let is_new = !self.ramps.has_target(index, value);
        if !self.ramps.set(index, value) {
            return;
        }
        self.dirty = true;
        match index {
            // Also for the same value: a voice can have other times (a modulation, a fast release).
            i if (AMP_ENV..MOD_ENV + ENV_PARAMS).contains(&i) => parts.envelopes = true,
            i if (MATRIX..VOICE_MODE).contains(&i) || (SLOT_ON1..FX_SLOT1).contains(&i) => {
                parts.matrix |= is_new;
            }
            // Automation sets the same mode again at each read.
            VOICE_MODE if is_new => self.release_all(),
            BEND_RANGE => self
                .expression
                .set_bend_range(self.ramps.target(BEND_RANGE)),
            _ => {}
        }
    }

    /// Compile the slots of the matrix and the routes of the kit.
    pub(super) fn build_matrix(&mut self) {
        let params = self.params();
        self.matrix.build(
            slot_routes(&params),
            self.kit.routes(),
            PARAM_COUNT,
            audio_target,
        );
        self.uses = ModUses::of(&self.matrix);
        if !self.uses.effects {
            self.chain.clear_mods(&params);
        }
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
    /// [`super::plans::refresh_parts`]). A ramp calls it for each frame.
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
        self.plans.refresh(parts, &v);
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

/// Set an envelope from the parameters at `base`.
fn set_env(env: &mut Adsr, p: &[f32; PARAM_COUNT], base: usize) {
    env.set(
        p[base + ATTACK],
        p[base + DECAY],
        p[base + SUSTAIN],
        p[base + RELEASE],
    );
}
