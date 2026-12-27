//! The sound design tools of the synth header: the A/B compare and "Mutate".
//!
//! The A/B compare keeps two states of an instrument: the state that plays
//! and the other one. A swap saves the state that plays and loads the other
//! one. The state is the preset state (see [`Controller::builtin_state`]):
//! the values, and for a Synth v2 also the Mod kit, the tables and the
//! voice route. A plugin gives its own state, with its Mod kit.
//!
//! The other state and the letter are in the instrument of the project (see
//! [`sounder_model::compare`]): a save, a copy, an undo and a redo take them along.
//!
//! "Mutate" moves each continuous parameter of an instrument by a random
//! step around its value in one undo step. The parameters that change the
//! pitch, the level or the voice count do not move (see [`FIXED_WORDS`]).

use sounder_dsp::param::ParamInfo;
use sounder_engine::{DeviceId, instrument_model_params, instrument_params};
use sounder_model::compare::Compare;
use sounder_plugin::Owner;

use super::Controller;

pub(super) mod saved;
#[cfg(test)]
mod tests;

/// The words of the parameter names that "Mutate" does not change: the
/// pitch, the output level, the voice count, the split and the arpeggiator
/// timing keep the part playable.
pub const FIXED_WORDS: [&str; 12] = [
    "volume",
    "output",
    "voices",
    "bend",
    "split",
    "coarse",
    "octave",
    "transpose",
    "semitone",
    "swing",
    "tune",
    "polyphony",
];

/// Give the parameter changes of "Mutate": each continuous parameter that is
/// not fixed (see [`FIXED_WORDS`]) moves by a random step of up to `amount`
/// (0 to 1) of its knob range around its knob position. `seed` selects the
/// random steps. A parameter at the same place gives no change.
pub fn mutation(infos: &[ParamInfo], values: &[f32], amount: f32, seed: u64) -> Vec<(usize, f32)> {
    let amount = amount.clamp(0.0, 1.0);
    // A multiply spreads close seeds (times of the window) over all bits.
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut random = move || {
        // xorshift64: a fast and good enough source for small steps.
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f32 / (1u64 << 53) as f32 * 2.0 - 1.0
    };
    infos
        .iter()
        .zip(values)
        .enumerate()
        .filter(|(_, (info, _))| info.steps.is_empty() && !is_fixed(info.name))
        .filter_map(|(index, (info, value))| {
            let position = info.to_normalized(*value);
            let moved = info.from_normalized((position + amount * random()).clamp(0.0, 1.0));
            (moved != *value).then_some((index, moved))
        })
        .collect()
}

/// Tell if "Mutate" keeps the parameter `name` (see [`FIXED_WORDS`]).
fn is_fixed(name: &str) -> bool {
    let lower = name.to_lowercase();
    FIXED_WORDS.iter().any(|word| lower.contains(word))
}

impl Controller {
    /// Give the A/B compare of the instrument of `owner`, or `None` before its first use.
    fn compare(&self, owner: Owner) -> Option<&Compare> {
        match owner {
            Owner::Instrument(track) => {
                let instrument = self.project.track(track)?.instrument.as_ref()?;
                instrument.compare.as_ref()
            }
            Owner::Chain(id) => self.project.chain_instrument(id)?.compare.as_ref(),
            Owner::Device(_) => None,
        }
    }

    /// Set the A/B compare of the instrument of `owner`.
    fn set_compare(&mut self, owner: Owner, compare: Compare) {
        let place = match owner {
            Owner::Instrument(track) => (self.project.track_mut(track))
                .and_then(|t| t.instrument.as_mut())
                .map(|i| &mut i.compare),
            Owner::Chain(id) => (self.project.chain_instrument_mut(id)).map(|i| &mut i.compare),
            Owner::Device(_) => None,
        };
        if let Some(place) = place {
            *place = Some(compare);
        }
    }

    /// Give the state that plays, for a side of the A/B compare of `owner`. A
    /// plugin also puts it into the project, so an undo gives back this state.
    fn playing_side(&mut self, owner: Owner) -> Result<Vec<u8>, String> {
        if matches!(owner, Owner::Device(_)) {
            return Err("Only an instrument has an A/B compare.".into());
        }
        let current = self.preset_state(owner)?;
        // The same state is not a change of the project.
        if (self.plugin_ref(owner)).is_some_and(|p| p.state.as_ref() != Some(&current))
            && let Some(plugin) = self.plugin_ref_mut(owner)
        {
            plugin.state = Some(current.clone());
        }
        Ok(current)
    }

    /// Tell if B of the A/B compare of `owner` plays now.
    pub fn compare_b(&self, owner: Owner) -> bool {
        self.compare(owner).is_some_and(|c| c.b)
    }

    /// Play A (`b` false) or B (`b` true) of the A/B compare of `owner`. A swap
    /// of two different states is one undo step. The first swap makes the other
    /// state a copy: it changes no sound and adds no step.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument does not exist or its state cannot
    /// load, for example of a plugin that does not run. Then nothing changes.
    pub fn compare_select(&mut self, owner: Owner, b: bool) -> Result<(), String> {
        if self.compare_b(owner) == b {
            return Ok(());
        }
        let current = self.playing_side(owner)?;
        let other = (self.compare(owner))
            .and_then(|c| c.other.as_deref())
            .filter(|other| *other != current)
            .map(<[u8]>::to_vec);
        if let Some(other) = other {
            let label = format!("A/B compare: {}", if b { "B" } else { "A" });
            self.apply_state(owner, other, &label)?;
        }
        self.set_compare(owner, Compare::new(b, current));
        Ok(())
    }

    /// Copy the state that plays to the other side of the A/B compare of
    /// `owner`. It is one undo step if the other side changes.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument does not exist or a plugin does not run.
    pub fn compare_copy(&mut self, owner: Owner) -> Result<(), String> {
        let current = self.playing_side(owner)?;
        let compare = self.compare(owner);
        if compare.and_then(|c| c.other.as_deref()) == Some(&current[..]) {
            return Ok(());
        }
        let b = compare.is_some_and(|c| c.b);
        let label = if b { "Copy B to A" } else { "Copy A to B" };
        self.checkpoint(label, None);
        self.set_compare(owner, Compare::new(b, current));
        Ok(())
    }

    /// Put the preset state `state` (as [`Self::preset_state`] gives it) into
    /// the device of `owner` in one undo step `label`. A plugin loads the
    /// state when it runs. The preset name stays.
    ///
    /// # Errors
    ///
    /// Gives a message if the state is not valid for the device or a plugin cannot load it.
    pub fn apply_state(&mut self, owner: Owner, state: Vec<u8>, label: &str) -> Result<(), String> {
        let Some(plugin_id) = self.plugin_ref(owner).map(|p| p.id.clone()) else {
            return self.apply_builtin_state(owner, state, label);
        };
        let values = if self.plugins.status(owner).is_some() {
            self.plugins.load_preset_state(owner, &state)
        } else {
            self.plugins.describe_state(&plugin_id, &state).map(|d| d.1)
        }
        .map_err(|e| format!("Cannot load the state: {e}."))?;
        self.checkpoint(label, None);
        if let Some(plugin) = self.plugin_ref_mut(owner) {
            plugin.state = Some(state);
        }
        if let Some(params) = self.plugin_params_mut(owner) {
            *params = values;
        }
        self.rebuild_graph();
        Ok(())
    }

    /// Move the continuous parameters of the instrument of `owner` (of a track,
    /// or a Sounder Patch in a rack chain) by random steps of up to `amount` (0 to 1) of their range (see [`mutation`]) in
    /// one undo step. Give the number of changed parameters.
    ///
    /// # Errors
    ///
    /// Gives a message if the track has no instrument or the chain has no patch.
    pub fn mutate(&mut self, owner: Owner, amount: f32, seed: u64) -> Result<usize, String> {
        let track = match owner {
            Owner::Instrument(track) => track,
            Owner::Device(id) | Owner::Chain(id) => {
                return self.mutate_chain_patch(id, amount, seed);
            }
        };
        let instrument = self
            .project
            .track(track)
            .and_then(|t| t.instrument.as_ref())
            .ok_or_else(|| format!("Track {track} has no instrument."))?;
        let infos = instrument_model_params(instrument);
        let values: Vec<f32> = (0..infos.len())
            .map(|i| {
                instrument
                    .params
                    .get(i)
                    .copied()
                    .unwrap_or(infos[i].default)
            })
            .collect();
        let changes = mutation(infos, &values, amount, seed);
        self.checkpoint("Mutate", None);
        for &(index, value) in &changes {
            self.apply_instrument_param(track, index, value)?;
        }
        Ok(changes.len())
    }

    /// Do [`Self::mutate`] with the knobs of the Sounder Patch `id` in a chain.
    fn mutate_chain_patch(
        &mut self,
        id: DeviceId,
        amount: f32,
        seed: u64,
    ) -> Result<usize, String> {
        let patch = (self.project.chain_patch(id)).ok_or("No rack chain has this patch.")?;
        let changes = mutation(instrument_params(patch.kind), &patch.params, amount, seed);
        self.edit_device(id, "Mutate", &changes)?;
        Ok(changes.len())
    }
}
