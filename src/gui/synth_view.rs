//! The synth that a panel shows, for its pictures: its parameters, their values and its notes.

use sounder_dsp::ParamInfo;
use sounder_engine::TrackId;

use super::synth_voices::Voices;
use crate::controller::Controller;

/// The synth of a track with what its pictures read.
#[derive(Clone, Copy)]
pub struct SynthView<'a> {
    /// The controller of the project.
    pub controller: &'a Controller,
    /// The track of the synth.
    pub track: TrackId,
    /// The parameters.
    pub infos: &'a [ParamInfo],
    /// The value of each parameter.
    pub values: &'a [f32],
    /// The notes that sound.
    pub voices: &'a Voices,
}

impl SynthView<'_> {
    /// Give the index of the parameter `name`.
    pub fn find(&self, name: &str) -> Option<usize> {
        self.infos.iter().position(|info| info.name == name)
    }

    /// Give the indices of the parameters `names`, or `None` if one is missing.
    pub fn find_all<const N: usize>(&self, names: [&str; N]) -> Option<[usize; N]> {
        let mut found = [0; N];
        for (index, name) in found.iter_mut().zip(names) {
            *index = self.find(name)?;
        }
        Some(found)
    }

    /// Give the value of parameter `index` (0 for a parameter without a value).
    pub fn value(&self, index: usize) -> f32 {
        self.values.get(index).copied().unwrap_or_default()
    }

    /// Give the position (0 to 1) of parameter `index`.
    pub fn normalized(&self, index: usize) -> f32 {
        self.infos[index].to_normalized(self.value(index))
    }

    /// Give the name of the step of parameter `index`, or an empty text.
    pub fn step_name(&self, index: usize) -> &'static str {
        let step = self.value(index).max(0.0).round() as usize;
        let steps = self.infos[index].steps;
        steps.get(step).copied().unwrap_or_default()
    }

    /// Give the value text of parameter `index`.
    pub fn text(&self, index: usize) -> String {
        self.infos[index].format(self.value(index))
    }
}

#[cfg(test)]
mod tests;
