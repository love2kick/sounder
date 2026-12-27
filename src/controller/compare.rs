//! The sound design tools of the synth header: the A/B compare and "Mutate".
//!
//! The A/B compare keeps two states of an instrument: the state that plays
//! and the other one. A swap saves the state that plays and loads the other
//! one. The state is the preset state (see [`Controller::builtin_state`]):
//! the values, and for a Synth v2 also the Mod kit, the tables and the
//! voice route. A plugin gives its own state, with its Mod kit.
//!
//! "Mutate" moves each continuous parameter of an instrument by a random
//! step around its value in one undo step. The parameters that change the
//! pitch, the level or the voice count do not move (see [`FIXED_WORDS`]).

use sounder_dsp::param::ParamInfo;
use sounder_engine::{DeviceId, instrument_model_params, instrument_params};
use sounder_plugin::Owner;

use super::Controller;

/// The two states of the A/B compare of one instrument.
#[derive(Debug, Clone, Default)]
pub(crate) struct Compare {
    /// Tells if B plays now.
    b: bool,
    /// The state that does not play now. `None` until the first swap: then
    /// the other state is a copy of the state that plays.
    other: Option<Vec<u8>>,
}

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
    /// Tell if B of the A/B compare of `owner` plays now.
    pub fn compare_b(&self, owner: Owner) -> bool {
        self.compare.get(&owner).is_some_and(|c| c.b)
    }

    /// Play A (`b` false) or B (`b` true) of the A/B compare of `owner`. A
    /// swap is one undo step. The first swap makes the other state a copy.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument does not exist or its state cannot load.
    pub fn compare_select(&mut self, owner: Owner, b: bool) -> Result<(), String> {
        let mut compare = self.compare.get(&owner).cloned().unwrap_or_default();
        if compare.b == b {
            return Ok(());
        }
        let current = self.preset_state(owner)?;
        let other = compare.other.take().unwrap_or_else(|| current.clone());
        if other != current {
            let label = format!("A/B compare: {}", if b { "B" } else { "A" });
            self.apply_state(owner, other, &label)?;
        }
        compare.other = Some(current);
        compare.b = b;
        self.compare.insert(owner, compare);
        Ok(())
    }

    /// Copy the state that plays to the other side of the A/B compare of `owner`.
    ///
    /// # Errors
    ///
    /// Gives a message if the instrument does not exist or a plugin does not run.
    pub fn compare_copy(&mut self, owner: Owner) -> Result<(), String> {
        let current = self.preset_state(owner)?;
        self.compare.entry(owner).or_default().other = Some(current);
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

#[cfg(test)]
mod tests {
    use super::*;

    fn infos() -> Vec<ParamInfo> {
        vec![
            ParamInfo::linear("Cutoff", 0.0, 100.0, 50.0, sounder_dsp::param::Unit::None),
            ParamInfo::linear(
                "Volume",
                -48.0,
                6.0,
                0.0,
                sounder_dsp::param::Unit::Decibels,
            ),
            ParamInfo::stepped("Wave", &["Saw", "Square"], 0),
            ParamInfo::linear(
                "Osc 2 coarse",
                -24.0,
                24.0,
                0.0,
                sounder_dsp::param::Unit::None,
            ),
        ]
    }

    #[test]
    fn mutate_moves_only_free_continuous_values_within_the_amount() {
        let infos = infos();
        let values = [50.0, 0.0, 1.0, 7.0];
        for seed in 1..50 {
            let changes = mutation(&infos, &values, 0.1, seed);
            assert!(changes.iter().all(|(index, _)| *index == 0), "{changes:?}");
            for (_, value) in changes {
                assert!((value - 50.0).abs() <= 10.0 + 1e-4, "{value}");
            }
        }
        // The same seed gives the same steps, another seed other steps.
        assert_eq!(
            mutation(&infos, &values, 0.5, 7),
            mutation(&infos, &values, 0.5, 7)
        );
        assert_ne!(
            mutation(&infos, &values, 0.5, 7),
            mutation(&infos, &values, 0.5, 8)
        );
        // No amount, no change.
        assert!(mutation(&infos, &values, 0.0, 3).is_empty());
    }
}
