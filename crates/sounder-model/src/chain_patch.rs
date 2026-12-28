//! A Sounder Patch as the instrument of a rack chain.
//!
//! The chain instrument has a device ID, as each instrument in a chain has one. The
//! automation, the modulators, the MIDI learn and the window reach the patch
//! by this ID. The knob values, the patch and the sample slots are in the
//! [`ChainInstrument`]. The audio of the samples is in the samples of the
//! track instrument (the rack), like the sample of a chain sampler.

use crate::automation::{AutomationLane, AutomationTarget};
use crate::device::DeviceId;
use crate::midi::{InstrumentKind, InstrumentModel, SamplerSample};
use crate::project::{Project, TrackId, TrackModel};
use crate::rack::{ChainInstrument, RackModel};

impl ChainInstrument {
    /// Tell if the instrument is a Sounder Patch.
    pub fn is_patch(&self) -> bool {
        self.kind == InstrumentKind::Patch && self.plugin.is_none()
    }

    /// Give the index of the sample in `slot` of a Sounder Patch (from 0) in
    /// the samples of the track instrument, or `None` for an empty slot.
    pub fn patch_sample(&self, slot: usize) -> Option<usize> {
        self.patch_samples.get(slot).copied().flatten()
    }

    /// Set the sample index of `slot` of a Sounder Patch (from 0). The list
    /// has no empty slots at its end.
    pub fn set_patch_sample(&mut self, slot: usize, sample: Option<usize>) {
        if self.patch_samples.len() <= slot {
            self.patch_samples.resize(slot + 1, None);
        }
        self.patch_samples[slot] = sample;
        while self.patch_samples.last().is_some_and(Option::is_none) {
            self.patch_samples.pop();
        }
    }

    /// Give the indices of all samples that the instrument plays.
    pub fn used_samples(&self) -> impl Iterator<Item = usize> + '_ {
        let slots = self.patch_samples.iter().copied().flatten();
        self.sample.into_iter().chain(slots)
    }
}

impl RackModel {
    /// Give the instruments of the chains.
    pub fn chain_instruments(&self) -> impl Iterator<Item = &ChainInstrument> {
        self.chains.iter().filter_map(|c| c.instrument.as_ref())
    }

    /// Give the ID of the Sounder Patch in chain `index`, or `None` for
    /// another instrument.
    pub fn chain_patch_id(&self, index: usize) -> Option<DeviceId> {
        let instrument = self.chains.get(index)?.instrument.as_ref()?;
        instrument.id.filter(|_| instrument.is_patch())
    }

    /// Bring the values of the patches of a loaded file into their ranges.
    pub(crate) fn normalize_patches(&mut self) {
        for instrument in self.chains.iter_mut().filter_map(|c| c.instrument.as_mut()) {
            instrument.patch = (instrument.patch.take()).map(|p| Box::new(p.normalized()));
        }
    }
}

impl InstrumentModel {
    /// Give the Sounder Patch with the ID `id` in the chains of the rack.
    pub fn chain_patch(&self, id: DeviceId) -> Option<&ChainInstrument> {
        let rack = self.rack.as_deref()?;
        rack.chain_instruments()
            .find(|i| i.is_patch() && i.id == Some(id))
    }

    /// Give the first index of the samples that is empty and that no chain uses.
    pub fn free_sample(&self) -> usize {
        let used: Vec<usize> = (self.rack.iter())
            .flat_map(|rack| rack.chain_instruments())
            .flat_map(ChainInstrument::used_samples)
            .collect();
        (0..)
            .find(|index| !used.contains(index) && self.sample(*index).is_none())
            .unwrap_or_default()
    }
}

impl TrackModel {
    /// Give the Sounder Patch with the ID `id` in a chain of the instrument
    /// rack of the track.
    pub fn chain_patch(&self, id: DeviceId) -> Option<&ChainInstrument> {
        self.instrument.as_ref()?.chain_patch(id)
    }
}

impl Project {
    /// Give the Sounder Patch with the ID `id` in a chain of an instrument rack.
    pub fn chain_patch(&self, id: DeviceId) -> Option<&ChainInstrument> {
        self.chain_instrument(id).filter(|i| i.is_patch())
    }

    /// Give the Sounder Patch with the ID `id` in a chain, for a change.
    pub fn chain_patch_mut(&mut self, id: DeviceId) -> Option<&mut ChainInstrument> {
        self.chain_instrument_mut(id).filter(|i| i.is_patch())
    }

    /// Give the sample in `slot` (from 0) of the chain patch `id`, or `None`
    /// for an empty slot or another device.
    pub fn chain_patch_sample(&self, id: DeviceId, slot: usize) -> Option<&SamplerSample> {
        let index = self.chain_patch(id)?.patch_sample(slot)?;
        let (track, _) = self.chain_instrument_place(id)?;
        self.track(track)?.instrument.as_ref()?.sample(index)
    }

    /// Give the track with the chain patch `id`.
    pub fn chain_patch_track(&self, id: DeviceId) -> Option<TrackId> {
        self.chain_patch(id)?;
        self.chain_instrument_place(id).map(|(track, _)| track)
    }

    /// Remove the automation lanes and the clip envelopes of the devices `gone`.
    pub fn forget_lanes(&mut self, gone: &[DeviceId]) {
        self.retain_lanes(
            |target| !matches!(target, AutomationTarget::Device(d, _) if gone.contains(&d)),
        );
    }
}

/// Let `lane` follow the new IDs (the pairs of the old and the new ID).
pub(crate) fn follow_lane(lane: &mut AutomationLane, new_ids: &[(DeviceId, DeviceId)]) {
    if let AutomationTarget::Device(old, param) = lane.target
        && let Some(&(_, new)) = new_ids.iter().find(|(from, _)| *from == old)
    {
        lane.target = AutomationTarget::Device(new, param);
    }
}

#[cfg(test)]
mod tests;
