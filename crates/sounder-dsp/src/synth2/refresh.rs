//! The values of the synth that follow from the parameters: the matrix, the
//! envelopes, the volume and the plans.

use sounder_core::level::db_to_gain;

use super::Synth2;
use super::frame::Values;
use super::params::{
    AMP_ENV, ATTACK, DECAY, FILTER_ENV, MOD_ENV, PARAM_COUNT, RELEASE, SUSTAIN, VOLUME,
};
use super::plans::{ModUses, REFRESH_ALL, REFRESH_VOLUME};
use super::targets::{audio_target, slot_routes};
use crate::envelope::Adsr;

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
