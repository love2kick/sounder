//! The synth that a panel shows, for its pictures: its parameters, their values and its notes.

use eframe::egui::{Id, Response, Ui};
use sounder_dsp::ParamInfo;
use sounder_engine::TrackId;
use sounder_ui::snap;

use super::actions::{Action, InstrumentAction};
use super::learn;
use super::synth_voices::Voices;
use crate::controller::{Controller, LearnTarget};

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
        self.infos[index].short_text(self.value(index), false)
    }

    /// Give the value of parameter `index` whose handle the user drags to `wanted`: with the
    /// steps and the marks of the parameter.
    pub fn settle(&self, ui: &Ui, index: usize, wanted: f32) -> f32 {
        let id = Id::unique(("synth hand", self.track.0, index));
        snap::settle(ui, id, &self.infos[index], self.value(index), wanted)
    }

    /// Give the action for a drag that moves parameter `index` by the part `way` of its range
    /// in this frame, or `None` without a change.
    pub fn move_by(&self, ui: &Ui, index: usize, way: f32) -> Option<Action> {
        let id = Id::unique(("synth hand", self.track.0, index));
        let new = snap::moved(ui, id, &self.infos[index], self.value(index), way)?;
        Some(InstrumentAction::Param(self.track, index, new).into())
    }

    /// Give a picture or a handle that changes the parameters `indices` its right-click menu with
    /// MIDI learn, and its mark.
    pub fn learn_menu(
        &self,
        ui: &Ui,
        response: &Response,
        indices: &[usize],
        actions: &mut Vec<Action>,
    ) {
        let part = |index: &usize| {
            let target = LearnTarget::Instrument(self.track, *index);
            (self.infos[*index].name, target)
        };
        let parts: Vec<_> = indices.iter().map(part).collect();
        learn::picture_menu(ui, response, self.controller, &parts, actions);
    }
}

#[cfg(test)]
mod tests;
