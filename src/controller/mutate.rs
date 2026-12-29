//! "Mutate" of the synth header: random steps of the parameters around the loaded sound.
//!
//! Each continuous parameter moves by a random step in one undo step. The mark of the parameter
//! ([`Mutation`]) tells how far: the output level, the pitch and the voice count stay, and a knob
//! that can make the sound silent moves by small steps. Many clicks do not run away: each click
//! pulls the values back to the sound before the first click, and a step over the end of a range
//! turns around.

use std::collections::HashMap;

use sounder_dsp::param::{Mutation, ParamInfo, Unit};
use sounder_engine::{DeviceId, instrument_model_params, instrument_params};
use sounder_model::InstrumentModel;
use sounder_plugin::Owner;
use sounder_synths::params::ParamSpec;

use super::Controller;

/// The part of the way back to the start that each click goes. So a value stays within about
/// three steps of its start.
const PULL: f32 = 0.3;

/// The difference of two knob positions that is a change of the user.
const SAME: f32 = 1e-4;

/// The words in the parameter names of the plugins of other vendors that do not move: such a plugin
/// has no marks.
const FIXED_WORDS: [&str; 13] = [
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
    "fine",
    "polyphony",
];

/// The sounds that the clicks on "Mutate" stay near, one for each instrument.
#[derive(Default)]
pub(super) struct Starts(HashMap<Owner, Start>);

/// The knob positions before the first click and after the last one.
struct Start {
    first: Vec<f32>,
    last: Vec<f32>,
}

impl Starts {
    /// Give the start of `owner`, whose knobs are at `now`. After another change of the sound (a
    /// knob, a preset, an undo) the present sound is the new start.
    fn of(&mut self, owner: Owner, now: &[f32]) -> Vec<f32> {
        let known = self.0.get(&owner).filter(|start| {
            let mut pairs = start.last.iter().zip(now);
            start.last.len() == now.len() && pairs.all(|(a, b)| (a - b).abs() < SAME)
        });
        known.map_or_else(|| now.to_vec(), |start| start.first.clone())
    }
}

/// Give the position of `value` for a step: from 0 to 1, as on the knob. A time from 0 has more
/// room for short times, else one step makes a short attack slow.
fn position(info: &ParamInfo, value: f32) -> f32 {
    let position = info.to_normalized(value);
    if is_time_from_zero(info) {
        position.cbrt()
    } else {
        position
    }
}

/// Give the value at a position of [`position`].
fn value_at(info: &ParamInfo, position: f32) -> f32 {
    info.from_normalized(if is_time_from_zero(info) {
        position.powi(3)
    } else {
        position
    })
}

fn is_time_from_zero(info: &ParamInfo) -> bool {
    info.unit == Unit::Seconds && !info.log && info.min == 0.0
}

fn positions(infos: &[ParamInfo], values: &[f32]) -> Vec<f32> {
    let pairs = infos.iter().zip(values);
    pairs.map(|(info, value)| position(info, *value)).collect()
}

/// Give the parameter changes of one click: each continuous parameter goes back to its position in
/// `start` by [`PULL`] and moves by a random step of up to `amount` (0 to 1) of its range, or less
/// (see [`Mutation::part`]). `seed` selects the random steps. A parameter at the same place gives no
/// change.
fn mutation(
    infos: &[ParamInfo],
    values: &[f32],
    start: &[f32],
    (amount, seed): (f32, u64),
) -> Vec<(usize, f32)> {
    let amount = amount.clamp(0.0, 1.0);
    if amount == 0.0 {
        return Vec::new();
    }
    // A multiply spreads close seeds (times of the window) over all bits.
    let mut state = seed.wrapping_mul(0x9e37_79b9_7f4a_7c15) | 1;
    let mut random = move || {
        // xorshift64: a fast and good enough source for small steps.
        state ^= state << 13;
        state ^= state >> 7;
        state ^= state << 17;
        (state >> 11) as f32 / (1u64 << 53) as f32 * 2.0 - 1.0
    };
    let mut changes = Vec::new();
    for (index, (info, value)) in infos.iter().zip(values).enumerate() {
        if !info.steps.is_empty() || info.mutation == Mutation::Kept {
            continue;
        }
        let now = position(info, *value);
        let start = start.get(index).copied().unwrap_or(now);
        let step = amount * info.mutation.part() * random();
        let moved = value_at(info, turned(now + PULL * (start - now) + step));
        if moved != *value {
            changes.push((index, moved));
        }
    }
    changes
}

/// Turn a position over an end of the range around: it goes back by the same way.
fn turned(position: f32) -> f32 {
    let position = position.abs();
    let position = if position > 1.0 {
        2.0 - position
    } else {
        position
    };
    position.clamp(0.0, 1.0)
}

/// Give the parameters of the Sounder synth with the plugin ID `id`.
fn synth_specs(id: &str) -> Option<&'static [ParamSpec]> {
    Some(match id {
        sounder_sketch::ID => &sounder_sketch::PARAMS,
        sounder_mono::ID => &sounder_mono::PARAMS,
        sounder_mdrc::ID => &sounder_mdrc::PARAMS,
        sounder_supernova::ID => &sounder_supernova::PARAMS,
        sounder_fm6::ID => &sounder_fm6::PARAMS,
        sounder_workstation::ID => &sounder_workstation::PARAMS,
        _ => return None,
    })
}

/// Give the parameters of `instrument` with their marks. CLAP does not carry the marks, so those of
/// a Sounder synth come from its own list.
fn marked_params(instrument: &InstrumentModel) -> Vec<ParamInfo> {
    let mut infos = instrument_model_params(instrument).to_vec();
    if let Some(plugin) = &instrument.plugin {
        let specs = synth_specs(&plugin.id);
        for (info, param) in infos.iter_mut().zip(&plugin.params) {
            info.mutation = match specs {
                Some(specs) => (specs.iter().find(|spec| spec.id == param.id))
                    .map_or(Mutation::Free, |spec| spec.mutation),
                None if has_fixed_word(info.name) => Mutation::Kept,
                None => Mutation::Free,
            };
        }
    }
    infos
}

/// Tell if the name of a parameter has one of [`FIXED_WORDS`].
fn has_fixed_word(name: &str) -> bool {
    let lower = name.to_lowercase();
    FIXED_WORDS.iter().any(|word| lower.contains(word))
}

impl Controller {
    /// Move the continuous parameters of the instrument of `owner` (of a track, or a Sounder Patch
    /// in a rack chain) by random steps of up to `amount` (0 to 1) of their range in one undo step.
    /// The output level, the pitch and the voice count stay. Give the number of changed parameters.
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
        let infos = marked_params(instrument);
        let value = |(i, info): (usize, &ParamInfo)| {
            let value = instrument.params.get(i).copied();
            value.unwrap_or(info.default)
        };
        let values: Vec<f32> = infos.iter().enumerate().map(value).collect();
        let changes = self.mutation_of(owner, &infos, &values, (amount, seed));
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
        let (infos, values) = (instrument_params(patch.kind), patch.params.clone());
        let changes = self.mutation_of(Owner::Chain(id), infos, &values, (amount, seed));
        self.edit_device(id, "Mutate", &changes)?;
        Ok(changes.len())
    }

    /// Give the changes of a click for the instrument of `owner`, and keep the start and the end.
    fn mutation_of(
        &mut self,
        owner: Owner,
        infos: &[ParamInfo],
        values: &[f32],
        step: (f32, u64),
    ) -> Vec<(usize, f32)> {
        let first = self.mutations.of(owner, &positions(infos, values));
        let changes = mutation(infos, values, &first, step);
        let mut new = values.to_vec();
        for &(index, value) in &changes {
            new[index] = value;
        }
        let last = positions(infos, &new);
        self.mutations.0.insert(owner, Start { first, last });
        changes
    }
}

#[cfg(test)]
mod tests;
