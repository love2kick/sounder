//! Copies of tracks and devices: they get new IDs, and all that names an old ID follows.

use crate::automation::{AutomationLane, AutomationTarget};
use crate::chain_patch::follow_lane;
use crate::device::{DeviceId, DeviceModel};
use crate::lines::free_name;
use crate::midi::InstrumentModel;
use crate::rack::{MacroTarget, RackModel, visit_devices_mut};

use super::Project;
use super::ids::TrackId;
use super::track::TrackModel;

impl Project {
    /// Put a copy of a track directly after it, and a copy of a group track
    /// after the tracks of the group. Give the ID of the copy.
    ///
    /// The copy gets the name with the next free number ("Bass" gives "Bass 2"),
    /// and new IDs for itself, its timeline clips and its devices. The automation
    /// lanes and clip envelopes of the devices follow the new device IDs. The copy
    /// is not armed. Gives `None` if the track does not exist.
    pub fn duplicate_track(&mut self, id: TrackId) -> Option<TrackId> {
        self.touch();
        let index = self.track_index(id)?;
        let mut copy = self.tracks[index].clone();
        copy.armed = false;
        copy.name = free_name(&copy.name, self.tracks.iter().map(|t| t.name.as_str()));
        let place = self.block_end(id)?;
        Some(self.adopt_track(place, copy).0)
    }

    /// Put `copy` at `index` in the track list with new IDs for the track, its
    /// clips and its devices. The macro mappings, the modulators and the
    /// automation follow the new IDs. Give the track ID and the old and new
    /// device IDs.
    pub(crate) fn adopt_track(
        &mut self,
        index: usize,
        mut copy: TrackModel,
    ) -> (TrackId, Vec<(DeviceId, DeviceId)>) {
        self.touch();
        copy.id = TrackId(self.next_track);
        self.next_track += 1;
        for clip in &mut copy.clips {
            clip.id = self.new_clip_id();
        }
        let mut new_ids = Vec::new();
        self.renumber_list(&mut copy.devices, &mut new_ids);
        if let Some(instrument) = &mut copy.instrument {
            for list in instrument.device_lists_mut() {
                self.renumber_list(list, &mut new_ids);
            }
            if let Some(rack) = &mut instrument.rack {
                follow_maps(rack, &new_ids);
                self.renumber_chain_instruments(rack, &mut new_ids);
            }
        }
        // A modulator can move a device of its track in another list (an instrument chain).
        follow_modulation(&mut copy.devices, &new_ids);
        if let Some(instrument) = &mut copy.instrument {
            for list in instrument.device_lists_mut() {
                follow_modulation(list, &new_ids);
            }
        }
        let follow = |lane: &mut AutomationLane| follow_lane(lane, &new_ids);
        copy.automation.iter_mut().for_each(&follow);
        copy.slots
            .iter_mut()
            .flatten()
            .flat_map(|slot| &mut slot.envelopes)
            .chain(copy.clips.iter_mut().flat_map(|clip| &mut clip.envelopes))
            .for_each(&follow);
        let copy_id = copy.id;
        self.tracks.insert(index.min(self.tracks.len()), copy);
        (copy_id, new_ids)
    }

    /// Give a copy of the instrument of track `from` with new IDs for the
    /// devices in its racks and pad chains. The macro mappings follow the new
    /// IDs. Gives `None` if the track has no instrument.
    pub fn instrument_copy(&mut self, from: TrackId) -> Option<InstrumentModel> {
        self.touch();
        let mut copy = self.track(from)?.instrument.clone()?;
        let mut new_ids = Vec::new();
        for list in copy.device_lists_mut() {
            self.renumber_list(list, &mut new_ids);
        }
        if let Some(rack) = &mut copy.rack {
            follow_maps(rack, &new_ids);
            self.renumber_chain_instruments(rack, &mut new_ids);
        }
        for list in copy.device_lists_mut() {
            follow_modulation(list, &new_ids);
        }
        Some(copy)
    }

    /// Give new IDs to the plugins and the patches in the chains of `rack`: a
    /// copy must not share an instance with the original. `new_ids` gets the
    /// pairs (old, new).
    pub(super) fn renumber_chain_instruments(
        &mut self,
        rack: &mut RackModel,
        new_ids: &mut Vec<(DeviceId, DeviceId)>,
    ) {
        for chain in &mut rack.chains {
            if let Some(id) = chain.instrument.as_mut().and_then(|i| i.id.as_mut()) {
                let new = self.new_device_id();
                new_ids.push((*id, new));
                *id = new;
            }
        }
    }

    /// Give new IDs to the devices in `list` and in their racks. The macro
    /// mappings of the racks follow the new IDs. `new_ids` gets the pairs (old, new).
    pub(super) fn renumber_list(
        &mut self,
        list: &mut [DeviceModel],
        new_ids: &mut Vec<(DeviceId, DeviceId)>,
    ) {
        let start = new_ids.len();
        visit_devices_mut(list, &mut |device| {
            let new = DeviceId(self.next_device);
            self.next_device += 1;
            new_ids.push((device.id, new));
            device.id = new;
        });
        let changed = &new_ids[start..];
        visit_devices_mut(list, &mut |device| {
            if let Some(rack) = &mut device.rack {
                follow_maps(rack, changed);
            }
        });
        follow_modulation(list, changed);
    }
}

/// Change the device IDs in the modulation targets of the devices in `list`
/// (and in their racks) from old to new.
pub(super) fn follow_modulation(list: &mut [DeviceModel], new_ids: &[(DeviceId, DeviceId)]) {
    visit_devices_mut(list, &mut |device| {
        for route in &mut device.modulation {
            if let AutomationTarget::Device(old, param) = route.target
                && let Some(&(_, new)) = new_ids.iter().find(|(from, _)| *from == old)
            {
                route.target = AutomationTarget::Device(new, param);
            }
        }
    });
}

/// Change the device IDs in the macro mappings of a rack from old to new.
pub(super) fn follow_maps(rack: &mut RackModel, new_ids: &[(DeviceId, DeviceId)]) {
    for map in &mut rack.maps {
        if let MacroTarget::Device(old, param) = map.target
            && let Some(&(_, new)) = new_ids.iter().find(|(from, _)| *from == old)
        {
            map.target = MacroTarget::Device(new, param);
        }
    }
}
