//! A Sounder Patch as the instrument of a rack chain.
//!
//! The patch has a device ID (see `sounder_model::chain_patch`). So the edits
//! of a patch, the knob values, the automation, the modulators and the MIDI
//! learn use the functions of the devices with this ID. This module has what
//! the devices do not have: the samples of the patch, in the samples of the
//! rack, and the parameter list and the names for a chain patch.

use std::path::{Path, PathBuf};

use sounder_dsp::ParamInfo;
use sounder_engine::{ChannelTarget, Command, DeviceId, TrackId, instrument_params, model_params};
use sounder_model::{
    AutomationTarget, ChainInstrument, ClipId, InstrumentKind, Project, RackOwner, SamplerSample,
    TimelineContent,
};
use sounder_patch::library::{GRAIN_SOURCE, SAMPLES};
use sounder_patch::{Graph, ModuleKind};
use sounder_plugin::Owner;

use super::devices::store_value;
use super::{Controller, PatchOwner};

/// Tell for each sample slot of a patch if a Granular module reads it, also in
/// a sub-patch.
pub fn read_slots(graph: &Graph) -> [bool; SAMPLES] {
    let mut slots = [false; SAMPLES];
    mark_slots(graph, &mut slots);
    slots
}

/// Mark the slots that the Granular modules of `graph` read.
fn mark_slots(graph: &Graph, slots: &mut [bool; SAMPLES]) {
    for module in &graph.modules {
        if module.kind == ModuleKind::Grain {
            let source = module.params.get(GRAIN_SOURCE).copied().unwrap_or(0.0);
            let slot = (source.round() as usize).checked_sub(1);
            if let Some(slot) = slot.and_then(|slot| slots.get_mut(slot)) {
                *slot = true;
            }
        }
        if let Some(sub) = &module.sub {
            mark_slots(sub, slots);
        }
    }
}

/// Write `value` to knob `index` of the chain patch `id` in `project`. Give
/// the clamped value, or `None` if no chain has the patch.
pub(super) fn store_chain_patch_param(
    project: &mut Project,
    id: DeviceId,
    index: usize,
    value: f32,
) -> Option<Result<f32, String>> {
    let instrument = project.chain_patch_mut(id)?;
    let all = instrument_params(instrument.kind);
    let Some(info) = all.get(index) else {
        return Some(Err(format!(
            "The Sounder Patch has no parameter {}.",
            index + 1
        )));
    };
    let value = info.clamp(value);
    store_value(&mut instrument.params, Some(all), index, value);
    Some(Ok(value))
}

/// Remove the samples of the chain instrument `gone` from the samples of
/// `track`. Call this after the instrument left its chain.
pub(super) fn drop_chain_samples(project: &mut Project, track: TrackId, gone: &ChainInstrument) {
    let Some(instrument) = project
        .track_mut(track)
        .and_then(|t| t.instrument.as_mut())
        .filter(|i| i.kind == InstrumentKind::Rack)
    else {
        return;
    };
    let used: Vec<usize> = (instrument.rack.iter())
        .flat_map(|rack| rack.chain_instruments())
        .flat_map(ChainInstrument::used_samples)
        .collect();
    for index in gone.used_samples().filter(|index| !used.contains(index)) {
        if instrument.sample(index).is_some() {
            instrument.set_sample(index, None);
        }
    }
}

impl Controller {
    /// Give an error if no device and no Sounder Patch in a chain has the ID `id`.
    pub(super) fn check_device(&self, id: DeviceId) -> Result<(), String> {
        if self.project.device(id).is_some() || self.project.chain_patch(id).is_some() {
            return Ok(());
        }
        Err(format!("Device {id} is gone. Select another device."))
    }

    /// Give the parameters of the device `id`, or of the Sounder Patch `id` in
    /// a chain. `None` if there is none.
    pub fn device_param_list(&self, id: DeviceId) -> Option<&'static [ParamInfo]> {
        if let Some(patch) = self.project.chain_patch(id) {
            return Some(instrument_params(patch.kind));
        }
        self.project.device(id).map(model_params)
    }

    /// Change a knob of the chain patch `id` without an undo step. The engine
    /// gets the value with a command: no new render graph. `None` if no chain
    /// has the patch.
    pub(super) fn apply_chain_patch_param(
        &mut self,
        id: DeviceId,
        index: usize,
        value: f32,
    ) -> Option<Result<f32, String>> {
        let value = match store_chain_patch_param(&mut self.project, id, index, value)? {
            Ok(value) => value,
            Err(text) => return Some(Err(text)),
        };
        self.send(Command::SetDeviceParam(id, index, value));
        if let Some(track) = self.project.chain_patch_track(id) {
            let target = AutomationTarget::Device(id, index);
            self.touch_parameter(ChannelTarget::Track(track), target, value);
        }
        Some(Ok(value))
    }

    /// Give the parameter values of the device `id`, or of the Sounder Patch
    /// `id` in a chain. `None` if there is none.
    pub fn device_param_values(&self, id: DeviceId) -> Option<&[f32]> {
        if let Some(patch) = self.project.chain_patch(id) {
            return Some(&patch.params);
        }
        self.project.device(id).map(|d| d.params.as_slice())
    }

    /// Give the name of the chain patch `id` for people, with the name of its
    /// chain: `Sounder Patch (Chain 2)`. `None` if no chain has the patch.
    pub fn chain_patch_label(&self, id: DeviceId) -> Option<String> {
        let name = self.project.chain_patch(id)?.name();
        Some(format!("{name} ({})", self.chain_patch_chain(id)?))
    }

    /// Give the name of the rack chain with the chain patch `id`, or `None`.
    pub fn chain_patch_chain(&self, id: DeviceId) -> Option<&str> {
        self.project.chain_patch(id)?;
        let (track, chain) = self.project.chain_instrument_place(id)?;
        let rack = self.project.rack(RackOwner::Instrument(track))?;
        Some(&rack.chains.get(chain)?.name)
    }

    /// Give the owner of the presets and of the A/B compare of a Sounder Patch.
    pub fn patch_preset_owner(&self, owner: PatchOwner) -> Owner {
        match owner {
            PatchOwner::Track(track) => Owner::Instrument(track),
            PatchOwner::Device(id) if self.project.chain_patch(id).is_some() => Owner::Chain(id),
            PatchOwner::Device(id) => Owner::Device(id),
        }
    }

    /// Give the sample in `slot` (from 0) of a Sounder Patch instrument, or `None`.
    pub fn patch_sample(&self, owner: PatchOwner, slot: usize) -> Option<&SamplerSample> {
        match owner {
            PatchOwner::Track(track) => {
                let instrument = self.project.track(track)?.instrument.as_ref()?;
                instrument.sample(slot)
            }
            PatchOwner::Device(id) => self.project.chain_patch_sample(id, slot),
        }
    }

    /// Give the track and the index of the sample in `slot` of a Sounder Patch
    /// instrument. A chain patch gets a free index for an empty slot (`make`).
    fn patch_sample_place(
        &mut self,
        owner: PatchOwner,
        slot: usize,
        make: bool,
    ) -> Result<Option<(TrackId, usize)>, String> {
        if slot >= SAMPLES {
            return Err(format!("A Sounder Patch has samples 1 to {SAMPLES}."));
        }
        let id = match owner {
            PatchOwner::Track(track) => return Ok(Some((track, slot))),
            PatchOwner::Device(id) => id,
        };
        let track = self.project.chain_patch_track(id).ok_or(
            "Only a Sounder Patch instrument (of a track or of a rack chain) has samples.",
        )?;
        let index = self
            .project
            .chain_patch(id)
            .and_then(|i| i.patch_sample(slot));
        if index.is_some() || !make {
            return Ok(index.map(|index| (track, index)));
        }
        let instrument = (self.project.track(track)).and_then(|t| t.instrument.as_ref());
        let free = instrument.map_or(0, |i| i.free_sample());
        if let Some(patch) = self.project.chain_patch_mut(id) {
            patch.set_patch_sample(slot, Some(free));
        }
        Ok(Some((track, free)))
    }

    /// Start the load of the audio file `path` into `slot` (from 0) of a
    /// Sounder Patch instrument of a track or of a rack chain.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner is not a Sounder Patch instrument, it does
    /// not have the slot, or the audio output does not run.
    pub fn load_patch_sample(
        &mut self,
        owner: PatchOwner,
        slot: usize,
        path: PathBuf,
    ) -> Result<(), String> {
        match self.patch_sample_place(owner, slot, true)? {
            Some((track, index)) => self.load_sample(track, index, path),
            None => Ok(()),
        }
    }

    /// Start the load of the audio of clip `clip` (its file) into `slot`
    /// (from 0) of a Sounder Patch instrument.
    ///
    /// # Errors
    ///
    /// Gives a message if the clip has no audio file or the owner is not a
    /// Sounder Patch instrument.
    pub fn load_sample_from_clip(
        &mut self,
        owner: PatchOwner,
        slot: usize,
        clip: ClipId,
    ) -> Result<(), String> {
        let (_, timeline) = self
            .project
            .clip(clip)
            .ok_or_else(|| format!("No clip {clip}."))?;
        if !matches!(timeline.content, TimelineContent::Audio(_)) {
            return Err(format!("Clip {clip} is not an audio clip."));
        }
        let file = timeline
            .file
            .clone()
            .ok_or_else(|| format!("Clip {clip} has no audio file. Save the project first."))?;
        self.load_patch_sample(owner, slot, file)
    }

    /// Remove the sample in `slot` (from 0) of a Sounder Patch instrument. One undo step.
    ///
    /// # Errors
    ///
    /// Gives a message if the owner is not a Sounder Patch instrument or it
    /// does not have the slot.
    pub fn clear_patch_sample(&mut self, owner: PatchOwner, slot: usize) -> Result<(), String> {
        let Some((track, index)) = self.patch_sample_place(owner, slot, false)? else {
            return Ok(());
        };
        self.clear_sample(track, index)?;
        if let PatchOwner::Device(id) = owner
            && let Some(patch) = self.project.chain_patch_mut(id)
        {
            patch.set_patch_sample(slot, None);
        }
        Ok(())
    }

    /// Start the load of `path` into the Sounder Patch `id` of a chain: into
    /// the first empty slot that the patch reads, else into the first slot
    /// that it reads.
    ///
    /// # Errors
    ///
    /// Gives a message if the patch reads no sample.
    pub(super) fn drop_patch_sample(&mut self, id: DeviceId, path: &Path) -> Result<(), String> {
        let slot = self.patch_drop_slot(id)?;
        self.load_patch_sample(PatchOwner::Device(id), slot, path.to_owned())
    }

    /// Give the slot for a file that the user drops on the chain patch `id`.
    pub(super) fn patch_drop_slot(&self, id: DeviceId) -> Result<usize, String> {
        let owner = PatchOwner::Device(id);
        let slots = read_slots(&self.patch(owner)?.graph);
        let read = || (0..SAMPLES).filter(|slot| slots[*slot]);
        let empty = read().find(|slot| self.patch_sample(owner, *slot).is_none());
        empty.or_else(|| read().next()).ok_or_else(|| {
            "The patch in this chain has no Granular module that reads a sample.".into()
        })
    }
}

#[cfg(test)]
mod tests;
